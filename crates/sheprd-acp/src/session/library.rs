//! Putting what the chat sends in the host's library (`crate::library`): an
//! agent's message once it is whole, each picture as it shows, and the files
//! a prompt carried. Entries a continued session replays were recorded when
//! they were first sent, so they are skipped.

use std::path::PathBuf;

use sheprd_chat_protocol::{Author, Change, EntryId, EntryKind, thread};
use sheprd_library::capture::Chat;

use super::{Session, Update};
use crate::library::{Record, Recorder, Sent};

#[derive(Debug, Default)]
pub(super) struct Shared {
    /// The agent message still streaming, recorded when it closes.
    open: Option<EntryId>,
    recorder: Option<Recorder>,
    /// The chat's first prompt, which the transcript may have dropped.
    title: Option<String>,
}

impl<R: FnMut(Update)> Session<R> {
    /// Records what the chat sends from now on.
    pub(crate) fn keep_library(&mut self, recorder: Recorder) {
        self.shared.recorder = Some(recorder);
    }

    /// Records what is left when the chat ends, and hands back the recorder
    /// for the caller to wait on.
    pub(crate) fn finish_library(&mut self) -> Option<Recorder> {
        self.share_open(None);
        self.shared.recorder.take()
    }

    /// Records the agent's message that streamed until now, unless `still`
    /// is that one.
    fn share_open(&mut self, still: Option<EntryId>) {
        let Some(open) = self.shared.open.take().filter(|open| Some(*open) != still) else {
            return;
        };
        let text = self
            .transcript
            .entry(open)
            .and_then(|entry| entry.kind.text().map(str::to_owned));
        if let Some(text) = text {
            self.record(open, Sent::Message(text));
        }
    }

    /// After `change` landed: records what it sent, or the message it ended.
    pub(super) fn share(&mut self, change: &Change) {
        if self.shared.recorder.is_none() || self.compacting {
            return;
        }
        let Change::Push { entry } = change else {
            return;
        };
        if self.loading.is_some() {
            self.shared.open = None;
            return;
        }
        self.share_open(Some(entry.id));
        match &entry.kind {
            EntryKind::Agent { .. } => self.shared.open = Some(entry.id),
            EntryKind::Image {
                author,
                image,
                caption,
            } => {
                let sent = Sent::Picture {
                    author: *author,
                    image: image.clone(),
                    caption: caption.clone(),
                    prompt: (*author == Author::User)
                        .then(|| self.last_prompt())
                        .flatten(),
                };
                self.record(entry.id, sent);
            }
            _ => {}
        }
    }

    /// Records files that went with a prompt by path; its pictures show in
    /// the transcript and are recorded there.
    pub(super) fn share_files(&mut self, files: Vec<PathBuf>, prompt: &str) {
        let entry = self.transcript.last_entry_id().unwrap_or(EntryId(0));
        if self.shared.title.is_none() && self.last_prompt().is_none() {
            self.shared.title = Some(thread::title(prompt)).filter(|title| !title.is_empty());
        }
        for path in files {
            let prompt = Some(prompt.to_owned());
            self.record(entry, Sent::File { path, prompt });
        }
    }

    fn last_prompt(&self) -> Option<String> {
        self.transcript
            .entries
            .iter()
            .rev()
            .find_map(|entry| match &entry.kind {
                EntryKind::User { text, .. } => Some(text.clone()),
                _ => None,
            })
    }

    fn record(&mut self, entry: EntryId, sent: Sent) {
        let Some(recorder) = self.shared.recorder.clone() else {
            return;
        };
        if self.shared.title.is_none() {
            self.shared.title =
                self.transcript
                    .entries
                    .iter()
                    .find_map(|entry| match &entry.kind {
                        EntryKind::User { text, .. } => Some(thread::title(text)),
                        _ => None,
                    });
        }
        let session = match (&self.transcript.thread, &self.acp_session) {
            (Some(thread), _) => thread.id.to_string(),
            (None, Some(session)) => session.to_string(),
            (None, None) => self.epoch.to_string(),
        };
        recorder.record(Record {
            at: i64::try_from(super::now_ms()).unwrap_or(i64::MAX),
            chat: Chat {
                agent: self.config.harness.map_or_else(
                    || self.config.agent.clone(),
                    |agent| agent.name().to_owned(),
                ),
                cwd: self.config.cwd.clone(),
                pane: self.config.pane.clone(),
                repository: None,
                session,
                title: self.shared.title.clone().unwrap_or_default(),
            },
            entry: entry.0,
            sent,
        });
    }
}
