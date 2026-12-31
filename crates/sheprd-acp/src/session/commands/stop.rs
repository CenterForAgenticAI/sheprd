//! What an explicit Stop tells the agent on its next turn.

use super::*;

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn cancel(&mut self, receipt: CommandId) -> Result<(), Rejection> {
        let waiting = self.transcript.queued.iter().any(|queued| !queued.held);
        if self.turn.is_none() && !waiting {
            return Err(Rejection::NotWorking);
        }
        // A storage fault must never prevent an emergency stop.
        let saved = self.save_hold(Some(receipt));
        // Send Now and the watchdog can also interrupt a turn. Only an
        // explicit stop withdraws the request, even if the reply races it.
        self.inbox.stop_note |= self.turn.is_some();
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
    /// Apply at dispatch so a held prompt prepared for steering before the
    /// stop also carries the note, without rereading any of its files.
    pub(super) fn after_stop(&mut self) {
        let note = crate::context::after_stop(self.sent.as_deref());
        let block = wire::ContentBlock::Text(wire::TextContent::new(&note));
        if self.sent.is_some() {
            self.blocks[0] = block;
        } else {
            self.blocks.insert(0, block);
        }
        self.sent = Some(note);
    }
}
