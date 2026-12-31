//! Stopping the agent and withdrawing the stopped request.

use super::*;

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn cancel(&mut self, receipt: CommandId) -> Result<(), Rejection> {
        let waiting = self.transcript.queued.iter().any(|queued| !queued.held);
        if self.turn.is_none() && !waiting {
            return Err(Rejection::NotWorking);
        }
        // A storage fault must never prevent an emergency stop.
        let saved = self.save_hold(Some(receipt));
        // Send Now can interrupt the agent too, without withdrawing the task.
        self.thread.stop_requested = self.turn;
        self.stop_turn()?;
        saved
    }

    /// Ends the running turn, declining what it asked.
    pub(in crate::session) fn stop_turn(&mut self) -> Result<(), Rejection> {
        self.inbox.stopping = self.turn.is_some();
        self.resolve_all();
        self.watchdog.clear();
        if self.cancel_network_wait() {
            return Ok(());
        }
        if self.turn.is_some()
            && let Some(session) = self.acp_session.clone()
            && let Err(error) = self
                .outbox
                .notify("session/cancel", &wire::CancelNotification::new(session))
        {
            self.fail(&error.to_string());
            return Err(Rejection::AgentUnavailable);
        }
        Ok(())
    }
}

impl Outgoing {
    /// Only inspect the app's own prefix. A person's text can look like
    /// a Sheprd note and must never be replaced.
    pub(super) fn after_stop(&mut self) {
        let original = self.sent.as_deref().and_then(crate::context::split);
        let note = crate::context::after_stop(original.map(|(note, _)| note));
        let block = wire::ContentBlock::Text(wire::TextContent::new(&note));
        if original.is_some() {
            self.blocks[0] = block;
        } else {
            self.blocks.insert(0, block);
        }
        self.sent = Some(match &self.handoff {
            Some(handoff) => format!("{note}\n\n{handoff}"),
            None => note,
        });
    }
}
