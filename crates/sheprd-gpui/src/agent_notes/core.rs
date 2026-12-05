//! Notes for an agent in a herdr-core terminal on this computer: typed in
//! through its core once its turn is over, as a terminal note on that pane
//! is (`window::annotate::core`), rather than left for `browser feedback`.
//! A tmux terminal has no such way in, so its notes are still kept.
//!
//! Until the text goes to the core, the batch can be taken back: by an
//! agent that starts waiting in `browser feedback --wait`, which then gets
//! it, or by its tab's Withdraw. One atomic step decides between taking it
//! back and sending it, so it is never both. A send whose answer is lost
//! may have been typed, so it is never offered twice; a failure before the
//! send keeps the notes for `browser feedback`.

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
    reply::{self, Failed, Replied, SendGate},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Instant,
};

/// Where a batch being typed is: waiting for its agent, gone to the core,
/// or taken back before that.
const WAITING: u8 = 0;
const SENDING: u8 = 1;
const TAKEN_BACK: u8 = 2;

/// A batch on its way into a herdr-core agent, until the core answers.
pub(super) struct Typing {
    id: u64,
    target: FeedbackKey,
    /// [`WAITING`], [`SENDING`], or [`TAKEN_BACK`].
    state: Arc<AtomicU8>,
    /// Ends the wait for the agent early once the batch is taken back.
    stop: Arc<AtomicBool>,
    /// Keeps the tab's send pending until the batch lands somewhere.
    pending: Option<Arc<()>>,
    /// Taken back by its tab rather than by a waiting agent.
    withdrawn: bool,
}

impl Typing {
    fn new(id: u64, target: FeedbackKey, pending: Option<Arc<()>>) -> Self {
        Self {
            id,
            target,
            state: Arc::new(AtomicU8::new(WAITING)),
            stop: Arc::new(AtomicBool::new(false)),
            pending,
            withdrawn: false,
        }
    }

    pub(super) fn carries(&self, live: &std::sync::Weak<()>) -> bool {
        super::carries(self.pending.as_ref(), live)
    }

    /// Whether it still waits for its agent, so it can be taken back.
    pub(super) fn waiting(&self) -> bool {
        self.state.load(Ordering::Acquire) == WAITING
    }

    /// Takes the batch back unless it already went to the core.
    fn take_back(&self) -> bool {
        let taken = self
            .state
            .compare_exchange(WAITING, TAKEN_BACK, Ordering::AcqRel, Ordering::Acquire)
            .is_ok();
        if taken {
            self.stop.store(true, Ordering::Release);
        }
        taken
    }

    /// Takes the batch back for its tab; `false` once it went to the core.
    pub(super) fn withdraw(&mut self) -> bool {
        self.withdrawn = self.take_back();
        self.withdrawn
    }

    /// The worker's side of [`Self::take_back`].
    fn gate(&self) -> Gate {
        Gate(self.state.clone())
    }

    /// A batch for `target` waiting for its agent.
    #[cfg(test)]
    pub(super) fn for_test(target: FeedbackKey, pending: Option<Arc<()>>) -> Self {
        Self::new(0, target, pending)
    }

    /// The worker's gate for this batch.
    #[cfg(test)]
    pub(super) fn gate_for_test(&self) -> Gate {
        self.gate()
    }
}

/// Lets the worker send a batch unless it was taken back, and gives it back
/// to the takers when the core refuses the send.
pub(super) struct Gate(Arc<AtomicU8>);

impl SendGate for Gate {
    fn open(&self) -> bool {
        match self
            .0
            .compare_exchange(WAITING, SENDING, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => true,
            Err(now) => now == SENDING,
        }
    }

    fn reopen(&self) {
        let _ = self
            .0
            .compare_exchange(SENDING, WAITING, Ordering::AcqRel, Ordering::Acquire);
    }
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
        let id = self.deliveries.next_typing;
        self.deliveries.next_typing += 1;
        let typing = Typing::new(id, batch.target.clone(), pending);
        let (gate, stop) = (typing.gate(), typing.stop.clone());
        self.deliveries.typing.push(typing);
        let work = cx.background_executor().spawn(async move {
            let until = Until {
                deadline: Instant::now() + HOLD,
                stop: &stop,
            };
            reply::when_free_gated(
                backend.core(),
                agent.terminal.as_str(),
                &agent.agent,
                &text,
                until,
                &gate,
            )
        });
        cx.spawn(async move |this, cx| {
            let sent = work.await;
            this.update(cx, |this, cx| this.core_typing_done(id, sent, batch, cx))
                .ok();
        })
        .detach();
    }

    /// The worker for batch `id` is done with `sent`.
    pub(super) fn core_typing_done(
        &mut self,
        id: u64,
        sent: Result<Replied, Failed>,
        batch: Batch,
        cx: &mut Context<Self>,
    ) {
        let at = self
            .deliveries
            .typing
            .iter()
            .position(|typing| typing.id == id);
        let Some(typing) = at.map(|at| self.deliveries.typing.remove(at)) else {
            return;
        };
        // Its tab took it back before any send, and already shows that:
        // whatever the worker found since, the notes are gone.
        if typing.withdrawn {
            return;
        }
        self.core_notes_taken(sent, batch, typing.pending, cx);
    }

    /// Takes back each batch whose agent now waits in `browser feedback
    /// --wait`, unless it already went to the core, so the wait gets it.
    /// Runs every tick.
    pub(super) fn poll_typing(&mut self, cx: &mut Context<Self>) {
        let Some(feedback) = cx.try_global::<Feedback>() else {
            return;
        };
        for typing in &self.deliveries.typing {
            if feedback.is_waiting(&typing.target) {
                typing.take_back();
            }
        }
    }

    /// Says where a batch typed into a herdr-core agent went.
    pub(super) fn core_notes_taken(
        &mut self,
        sent: Result<Replied, Failed>,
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
            Err(Failed {
                error,
                sending: true,
            }) => {
                tracing::warn!(%error, "Notes typed into a herdr-core agent may have arrived");
                self.show_flash(Flash::warning(fl!("agent-notes-unconfirmed")), cx);
                return;
            }
            // Taken back before the send, for an agent now waiting for them.
            Err(Failed {
                error: sheprd_core_client::Error::Stopped,
                ..
            }) if cx
                .try_global::<Feedback>()
                .is_some_and(|feedback| feedback.is_waiting(&batch.target)) =>
            {
                cx.default_global::<Feedback>().keep(batch, pending);
                self.show_flash(Flash::success(fl!("agent-notes-sent-waiting")), cx);
                return;
            }
            Err(Failed { error, .. }) => {
                tracing::warn!(%error, "Could not type notes into a herdr-core agent");
                keep_for_feedback(batch, pending, Kept::Unreachable, cx)
            }
        };
        self.show_flash(flash, cx);
    }
}
