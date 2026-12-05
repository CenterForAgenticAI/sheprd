//! Notes for an agent in a herdr-core terminal on this computer: typed in
//! through its core once its turn is over, as a terminal note on that pane
//! is (`window::annotate::core`), rather than left for `browser feedback`.
//! A tmux terminal has no such way in, so its notes are still kept.
//!
//! While the batch waits for the agent, an agent that starts waiting in
//! `browser feedback --wait` takes it instead: the typing is stopped, and
//! a stop before the send means the notes were never typed. A send whose
//! answer is lost may have been typed, so it is never offered twice.

use super::{HOLD, Kept, keep_for_feedback};
use crate::browser::Feedback;
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    browser::{Batch, FeedbackKey},
    core_terminals::Host,
    window::Flash,
};
use gpui::Context;
use sheprd_backend::TerminalId;
use sheprd_core_client::{
    CoreBackend,
    agent::Until,
    reply::{self, Replied},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// A batch on its way into a herdr-core agent, until the core answers.
pub(super) struct Typing {
    id: u64,
    target: FeedbackKey,
    /// Set once an agent waits in `browser feedback --wait` for it.
    stop: Arc<AtomicBool>,
    /// Keeps the tab's send pending until the batch lands somewhere.
    pending: Option<Arc<()>>,
}

impl Typing {
    pub(super) fn carries(&self, live: &std::sync::Weak<()>) -> bool {
        super::carries(self.pending.as_ref(), live)
    }

    /// A batch for `target` being typed, and its stop flag.
    #[cfg(test)]
    pub(super) fn for_test(target: FeedbackKey) -> (Self, Arc<AtomicBool>) {
        let stop = Arc::new(AtomicBool::new(false));
        let typing = Self {
            id: 0,
            target,
            stop: stop.clone(),
            pending: Some(Arc::new(())),
        };
        (typing, stop)
    }
}

/// Whether the core may have typed the notes although the call failed: its
/// answer was lost or late, so the send may have been carried out.
pub(super) fn may_have_sent(error: &sheprd_core_client::Error) -> bool {
    use sheprd_core_client::{Error, Method};
    matches!(
        error,
        Error::Lost | Error::Io(_) | Error::Frame(_) | Error::Timeout(Method::TerminalSend)
    )
}

/// The agent in a herdr-core terminal a batch is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CoreAgent {
    pub(super) host: Host,
    /// Its address, which the core answers to.
    pub(super) terminal: TerminalId,
    /// Its name, so the notes never reach another program that took the
    /// terminal since.
    pub(super) agent: String,
}

impl SheprdWindow {
    /// The agent in the herdr-core terminal `target` names, when one of this
    /// window's tabs types into it, or it is the shell shown in place of
    /// Herdr 1, and the core lists an agent running there.
    pub(super) fn core_agent(&self, target: &FeedbackKey) -> Option<CoreAgent> {
        let terminal = crate::chat::core_pane::terminal_of(&target.pane_id)?;
        if terminal.is_tmux()
            || self.core_pane_scope(&target.pane_id).as_ref() != Some(&target.scope)
        {
            return None;
        }
        let terminals = &self.core_terminals;
        let (host, info) = match terminals.tab_of(&terminal) {
            Some(tab) if terminals.types_into(tab) => {
                (terminals.host_of(tab), terminals.info(tab, &terminal)?)
            }
            Some(_) => return None,
            None if terminals.fallback_terminal() == Some(&terminal) => {
                (Host::Local, terminals.reported(&Host::Local, &terminal)?)
            }
            None => return None,
        };
        Some(CoreAgent {
            agent: sheprd_core_client::agent_name(info)?,
            terminal: info.id.clone(),
            host,
        })
    }

    /// The core `agent` runs in, while it answers.
    pub(super) fn core_backend(&self, agent: &CoreAgent) -> Option<CoreBackend> {
        self.core_terminals.host_backend(&agent.host).cloned()
    }

    /// Types `batch` into `agent`'s terminal off the UI thread once its turn
    /// is over, holding `pending` until then; what it certainly did not take
    /// is kept for `browser feedback`.
    pub(super) fn type_core_notes(
        &mut self,
        backend: CoreBackend,
        agent: CoreAgent,
        batch: Batch,
        pending: Option<Arc<()>>,
        cx: &mut Context<Self>,
    ) {
        let text = batch.text.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let id = self.deliveries.next_typing;
        self.deliveries.next_typing += 1;
        self.deliveries.typing.push(Typing {
            id,
            target: batch.target.clone(),
            stop: stop.clone(),
            pending,
        });
        let work = cx.background_executor().spawn(async move {
            let until = Until {
                deadline: Instant::now() + HOLD,
                stop: &stop,
            };
            reply::when_free(
                backend.core(),
                agent.terminal.as_str(),
                &agent.agent,
                &text,
                until,
            )
        });
        cx.spawn(async move |this, cx| {
            let sent = work.await;
            this.update(cx, |this, cx| {
                let at = this
                    .deliveries
                    .typing
                    .iter()
                    .position(|typing| typing.id == id);
                let pending = at.and_then(|at| this.deliveries.typing.remove(at).pending);
                this.core_notes_taken(sent, batch, pending, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Stops typing a batch whose agent now waits in `browser feedback
    /// --wait`, so the wait takes it. Runs every tick.
    pub(super) fn poll_typing(&mut self, cx: &mut Context<Self>) {
        let Some(feedback) = cx.try_global::<Feedback>() else {
            return;
        };
        for typing in &self.deliveries.typing {
            if feedback.is_waiting(&typing.target) {
                typing.stop.store(true, Ordering::Release);
            }
        }
    }

    /// Says where a batch typed into a herdr-core agent went.
    pub(super) fn core_notes_taken(
        &mut self,
        sent: sheprd_core_client::Result<Replied>,
        batch: Batch,
        pending: Option<Arc<()>>,
        cx: &mut Context<Self>,
    ) {
        let (flash, _) = match sent {
            Ok(Replied::Sent) => {
                self.show_flash(Flash::success(fl!("agent-notes-sent")), cx);
                return;
            }
            Ok(Replied::Gone) => keep_for_feedback(batch, pending, Kept::NoAgent, cx),
            // Stopped before the send, for an agent now waiting for them.
            Err(sheprd_core_client::Error::Stopped) => {
                let waiting = cx
                    .try_global::<Feedback>()
                    .is_some_and(|feedback| feedback.is_waiting(&batch.target));
                if !waiting {
                    keep_for_feedback(batch, pending, Kept::NotReady, cx)
                } else {
                    cx.default_global::<Feedback>().keep(batch, pending);
                    (
                        Flash::success(fl!("agent-notes-sent-waiting")),
                        super::Delivered::Agent,
                    )
                }
            }
            Err(error) if may_have_sent(&error) => {
                tracing::warn!(%error, "Notes typed into a herdr-core agent may have arrived");
                (
                    Flash::warning(fl!("agent-notes-unconfirmed")),
                    super::Delivered::Agent,
                )
            }
            Err(error) => {
                tracing::warn!(%error, "Could not type notes into a herdr-core agent");
                keep_for_feedback(batch, pending, Kept::Unreachable, cx)
            }
        };
        self.show_flash(flash, cx);
    }
}
