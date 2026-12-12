//! A new worktree's chat asked its first prompt from the dialog. The prompt
//! rides as the chat's brief, as `sheprd chat new --prompt` sends one: a
//! private file `sheprd-acp` reads, then deletes, written off the UI thread
//! and copied to the host first when the chat runs on another one. A
//! terminal agent takes its prompt as text instead, once it is ready.

use super::Landing;
use crate::{
    SheprdWindow,
    chat::brief::{Brief, stage},
    menu::worktree_backend::Backend,
    teleport::Host,
};
use gpui::{AppContext as _, Context, Task, Window};
use sheprd_chat_protocol::Agent;
use sheprd_client::ConnectTarget;
use std::{path::PathBuf, sync::atomic::AtomicBool};

/// Writes `prompt` as a brief a chat on `target` can read. Blocking work
/// runs on the background executor.
fn write_brief(
    prompt: String,
    target: ConnectTarget,
    cx: &mut Context<SheprdWindow>,
) -> Task<Result<Brief, crate::chat::brief::Error>> {
    cx.background_executor().spawn(async move {
        let brief = Brief::write(&prompt, None)?;
        if !target.is_remote() {
            return Ok(brief);
        }
        let copied = stage(&brief, &target, &AtomicBool::new(false));
        if copied.is_err() {
            brief.discard();
        }
        copied
    })
}

/// Where a kept checkout lands, for [`SheprdWindow::land_kept_prompted`].
pub(crate) struct Kept {
    pub(crate) backend: Option<Backend>,
    pub(crate) label: Option<String>,
    pub(crate) checkout: PathBuf,
    pub(crate) background: Option<crate::browser::Scope>,
    pub(crate) target: ConnectTarget,
}

impl SheprdWindow {
    /// Says the new chat starts without the prompt its brief could not carry.
    fn prompt_lost(&mut self, error: &crate::chat::brief::Error, cx: &mut Context<Self>) {
        tracing::warn!(%error, "The new worktree's chat starts without its prompt");
        self.local_error = Some(crate::i18n::fl!(
            "worktree-landing-prompt-failed",
            // Brief errors have no localized text yet; the finder shows
            // the same English reason.
            error = error.to_string()
        ));
        cx.notify();
    }

    /// The chat a Herdr 1 checkout lands in, started in `pane` with
    /// `prompt` as its brief once the brief is written.
    pub(super) fn land_prompted_chat(
        &mut self,
        host: Host,
        pane: &str,
        agent: Agent,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        let target = self.endpoints[self.selected_endpoint]
            .connection
            .target
            .clone();
        let written = write_brief(prompt, target, cx);
        let pane = pane.to_owned();
        cx.spawn(async move |this, cx| {
            let brief = match written.await {
                Ok(brief) => brief,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        // The chat still starts; only its prompt is lost.
                        this.prompt_lost(&error, cx);
                        this.land_chat(host, &pane, agent, cx);
                    });
                    return;
                }
            };
            let kept = brief.clone();
            let landed = this.update(cx, |this, cx| {
                this.chats.brief = Some(brief);
                this.land_chat(host, &pane, agent, cx);
                this.chats.brief = None;
            });
            if landed.is_err() {
                cx.background_spawn(async move { kept.discard() }).detach();
            }
        })
        .detach();
    }

    /// Lands a kept checkout whose `chosen` agent is asked `prompt` first:
    /// a terminal agent takes it as text once ready, a chat as its brief.
    pub(crate) fn land_kept_prompted(
        &mut self,
        chosen: Landing,
        prompt: String,
        kept: Kept,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Landing::Chat(_) = chosen else {
            // A Herdr 2 agent is typed into a shell by `sheprd_remote::work`,
            // which sends the prompt once the agent says it is ready. The
            // dialog offers no prompt for another backend's agent.
            if let Some(backend) = kept.backend.filter(|backend| *backend != Backend::CORE) {
                self.land_worktree_backend(
                    backend,
                    Some(chosen),
                    kept.label,
                    kept.checkout,
                    kept.background,
                    window,
                    cx,
                );
                return;
            }
            return self.land_kept_asking(
                Some(chosen),
                kept.label,
                kept.checkout,
                Some(prompt),
                window,
                cx,
            );
        };
        let written = write_brief(prompt, kept.target.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let brief = written.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let brief = match brief {
                    Ok(brief) => Some(brief),
                    Err(error) => {
                        this.prompt_lost(&error, cx);
                        None
                    }
                };
                this.chats.brief.clone_from(&brief);
                let started = match kept.backend {
                    Some(backend) => this.land_worktree_backend(
                        backend,
                        Some(chosen),
                        kept.label,
                        kept.checkout,
                        kept.background,
                        window,
                        cx,
                    ),
                    None => {
                        this.land_kept(Some(chosen), kept.label, kept.checkout, window, cx);
                        true
                    }
                };
                this.chats.brief = None;
                if !started && let Some(brief) = brief {
                    cx.background_spawn(async move { brief.discard() }).detach();
                }
            });
        })
        .detach();
    }
}
