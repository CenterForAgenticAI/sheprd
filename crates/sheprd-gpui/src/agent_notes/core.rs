//! Notes for an agent in a herdr-core terminal on this computer: typed in
//! through its core once its turn is over, as a terminal note on that pane
//! is (`window::annotate::core`), rather than left for `browser feedback`.
//! A tmux terminal has no such way in, so its notes are still kept.

use super::{HOLD, Kept, keep_for_feedback};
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
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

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
    /// is over, holding `pending` until then; what it does not take is kept
    /// for `browser feedback`.
    pub(super) fn type_core_notes(
        &mut self,
        backend: CoreBackend,
        agent: CoreAgent,
        batch: Batch,
        pending: Option<Arc<()>>,
        cx: &mut Context<Self>,
    ) {
        let text = batch.text.clone();
        let work = cx.background_executor().spawn(async move {
            let stop = AtomicBool::new(false);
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
                this.core_notes_taken(sent, batch, pending, cx)
            })
            .ok();
        })
        .detach();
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
            Err(error) => {
                tracing::warn!(%error, "Could not type notes into a herdr-core agent");
                keep_for_feedback(batch, pending, Kept::Unreachable, cx)
            }
        };
        self.show_flash(flash, cx);
    }
}
