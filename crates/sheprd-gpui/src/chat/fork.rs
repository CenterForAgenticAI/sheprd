//! A prompt fork starts a fresh ACP thread beside its source. Only a
//! one-shot continuation ID reaches the shell, never the conversation.
use super::{
    StartError, Surface,
    resume::{Resume, SessionStart},
};
use crate::{SheprdWindow, i18n::fl, window::Flash};
use gpui::{Context, Task};
use sheprd_chat_protocol::{
    Agent, EntryId,
    thread::{
        self, ThreadId,
        continuation::{
            Launch, OPTION, Parent,
            excerpt::{self, Boundary},
        },
    },
};
use std::{path::PathBuf, time::Duration};

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("Another fork is being prepared.")]
    Busy,
    #[error("The source chat is unavailable or changed. Select the prompt again.")]
    Changed,
    #[error(transparent)]
    Excerpt(#[from] excerpt::Error),
    #[error(transparent)]
    Start(#[from] StartError),
    #[error(transparent)]
    Thread(#[from] thread::Error),
    #[error("Update sheprd-acp on this computer to fork a prompt.")]
    Unsupported,
}

struct Prepared {
    dir: PathBuf,
    id: ThreadId,
    agent: Agent,
    cwd: PathBuf,
}

fn prepare(dir: PathBuf, parent: Parent) -> Result<Prepared, Error> {
    let record = thread::Record::read(&thread::record_path(&dir, &parent.thread))?;
    if record.thread.id != parent.thread {
        return Err(Error::Changed);
    }
    let agent = excerpt::agent_at(&record.thread, parent.through).ok_or(Error::Changed)?;
    let redact = sheprd_traces::redact::Redactor::new(std::env::home_dir().as_deref());
    let context = excerpt::load(&dir, parent.thread, parent.through, Boundary::Prompt, |s| {
        redact.redact(s)
    })?;
    let id = ThreadId::random();
    Launch {
        fork: None,
        cwd: record.cwd.clone(),
        parent: Some(parent),
        agent,
        quote: excerpt::quote(&context.text)?,
    }
    .write(&dir, id)?;
    Ok(Prepared {
        dir,
        id,
        agent,
        cwd: record.cwd,
    })
}

impl SheprdWindow {
    fn fork_source(&self, pane: &str, display: EntryId) -> Result<Parent, Error> {
        let chat = self.chats.pane(pane).ok_or(Error::Changed)?;
        let t = chat.session.transcript();
        if !chat.target.is_local() || !chat.attached() || t.read_only {
            return Err(Error::Changed);
        }
        Ok(Parent {
            thread: t.thread.as_ref().ok_or(Error::Changed)?.id,
            through: excerpt::saved_id(t.session.as_ref().ok_or(Error::Changed)?, display),
        })
    }

    fn open_prompt_fork(
        &mut self,
        pane: &str,
        display: EntryId,
        source: &Parent,
        fork: &Prepared,
        focus: bool,
        cx: &mut Context<Self>,
    ) -> Result<Agent, Error> {
        if self.fork_source(pane, display)? != *source {
            return Err(Error::Changed);
        }
        let agent = fork.agent;
        let resume = Resume {
            session: SessionStart::Fork(fork.id),
            cwd: fork.cwd.clone(),
        };
        self.with_resume(resume, cx, |view, cx| {
            // Focus can move while the host reads the transcript. Use the
            // source pane's own backend and workspace in every case.
            let chat = view.chats.pane(pane).ok_or(StartError::PaneClosed)?;
            match &chat.target.surface {
                Surface::Core(_) if focus => {
                    let tab = view.core_chat_tab(pane).ok_or(StartError::PaneClosed)?;
                    view.start_core_chat_in_tab(agent, tab, None, cx)
                }
                Surface::Core(_) => view.start_core_chat_beside(agent, pane, None, cx),
                Surface::Herdr => {
                    if !view
                        .live
                        .snapshot
                        .as_ref()
                        .is_some_and(|s| s.panes.iter().any(|p| p.pane_id == pane))
                    {
                        return Err(StartError::PaneClosed);
                    }
                    view.start_chat_with_focus(agent, Some(pane), None, focus)
                }
                Surface::RemoteCore { .. } => Err(StartError::ResumeRemote),
            }
        })?;
        Ok(agent)
    }

    pub(crate) fn fork_prompt(
        &mut self,
        pane: String,
        through: EntryId,
        focus: bool,
        cx: &mut Context<Self>,
    ) -> Result<Task<Result<Agent, Error>>, Error> {
        if self.chats.forking {
            return Err(Error::Busy);
        }
        let source = self.fork_source(&pane, through)?;
        let parent = source.clone();
        let program = self.local_brief_program()?;
        self.chats.forking = true;
        if focus {
            self.show_flash(Flash::hint(fl!("chat-fork-reading")), cx);
        }
        cx.notify();
        let read = cx.background_executor().spawn(async move {
            if !sheprd_client::agent_choice::offers(&program, OPTION) {
                return Err(Error::Unsupported);
            }
            prepare(thread::threads_dir().ok_or(Error::Changed)?, parent)
        });
        Ok(cx.spawn(async move |this, cx| {
            let prepared = read.await;
            let cleanup = prepared
                .as_ref()
                .ok()
                .map(|fork| (fork.dir.clone(), fork.id));
            let started = this
                .update(cx, |view, cx| {
                    view.chats.forking = false;
                    cx.notify();
                    let fork = prepared?;
                    let agent = view.open_prompt_fork(&pane, through, &source, &fork, focus, cx)?;
                    if focus {
                        view.show_flash(
                            Flash::hint(fl!("chat-home-starting", agent = agent.display_name())),
                            cx,
                        );
                    }
                    Ok(agent)
                })
                .unwrap_or(Err(Error::Changed));
            // A successful queue can still fail before ACP consumes the file.
            if let Some((dir, id)) = cleanup {
                let expiry = started
                    .is_ok()
                    .then(|| cx.background_executor().timer(Duration::from_secs(60)));
                cx.background_executor()
                    .spawn(async move {
                        if let Some(expiry) = expiry {
                            expiry.await;
                        }
                        Launch::discard(&dir, id);
                    })
                    .detach();
            }
            started
        }))
    }

    pub(in crate::chat) fn fork_prompt_or_flash(
        &mut self,
        pane: String,
        id: EntryId,
        cx: &mut Context<Self>,
    ) {
        let task = self.fork_prompt(pane, id, true, cx);
        cx.spawn(async move |this, cx| {
            let result = match task {
                Ok(task) => task.await,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                let _ = this.update(cx, |view, cx| {
                    view.show_flash(
                        Flash::warning(fl!("chat-start-failed", error = error.to_string())),
                        cx,
                    );
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_chat_protocol::{
        Entry, EntryKind,
        thread::{Record, Thread, file::Writer},
    };

    #[test]
    fn prepare_leaves_the_live_thread_alone_and_writes_one_private_child() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let id = ThreadId::random();
        let record = Record {
            thread: Thread::new(id, Agent::Claude),
            cwd: dir.path().to_owned(),
            title: "Source".into(),
            created_ms: 1,
            updated_ms: 2,
        };
        record.write(dir.path())?;
        let mut writer = Writer::open(dir.path(), &id)?;
        let prompt = Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                text: "chosen text".into(),
                files: 0,
                guest: None,
                note: Some("hidden".into()),
            },
        };
        let reply = Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "later".into(),
            },
        };
        writer.append(&[&prompt, &reply])?;
        let parent = Parent {
            thread: id,
            through: prompt.id,
        };
        let prepared = prepare(dir.path().to_owned(), parent.clone())?;
        assert_ne!(prepared.id, id);
        let child = Launch::take(dir.path(), prepared.id)?;
        assert_eq!(child.parent, Some(parent));
        assert_eq!(child.agent, Agent::Claude);
        assert_eq!(child.cwd, record.cwd);
        assert!(child.fork.is_none());
        assert!(child.quote.contains("chosen text"));
        assert!(!child.quote.contains("later") && !child.quote.contains("hidden"));
        assert!(Launch::take(dir.path(), prepared.id).is_err());
        assert_eq!(
            writer.read_entries(&[prompt.id, reply.id])?,
            [prompt, reply]
        );
        Ok(())
    }
}
