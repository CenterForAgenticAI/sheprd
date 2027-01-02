//! Bounded delivery and replay of commands awaiting acknowledgement.

use crate::chat::{
    Error, Result,
    session::{MAX_PENDING, Pending, Session},
};
use sheprd_chat_protocol::{ClientMessage, Command, CommandId, Rejection};

/// Connections a command reaches before it is given up: a program that
/// drops the connection on a command it cannot read would otherwise get it
/// again on every reconnect and never come back. Only connections the
/// program greeted count, so an outage alone never drops a prompt.
pub(super) const SENDS: u8 = 2;

impl Session {
    /// A disconnected writer leaves the command for reconnect. A writer
    /// that refused it must never deliver it after we report a failed send.
    pub(in crate::chat) fn submit_to(
        &mut self,
        command: Command,
        send: impl FnOnce(ClientMessage) -> Result<()>,
    ) -> Result<CommandId> {
        let message = self.submit(command)?;
        let ClientMessage::Command { id, .. } = message else {
            return Err(Error::NotAttached);
        };
        match send(message) {
            Ok(()) | Err(Error::NotAttached) => Ok(id),
            Err(error) => {
                self.pending.retain(|pending| pending.id != id);
                Err(error)
            }
        }
    }

    /// Records `command` as waiting and returns the message that sends it.
    pub(crate) fn submit(&mut self, command: Command) -> Result<ClientMessage> {
        if self.transcript.read_only {
            return Err(Error::ReadOnly);
        }
        if self.pending.len() >= MAX_PENDING {
            return Err(Error::Busy);
        }
        let id = CommandId::random();
        if !matches!(command, Command::EditQueued { .. }) {
            self.rejection = None;
        }
        self.pending.push(Pending {
            command: command.clone(),
            id,
            // Out now on a greeted connection, else with the next one's resends.
            sends: u8::from(self.welcomed),
        });
        Ok(ClientMessage::Command { command, id })
    }

    /// The commands to send again on a new connection, in order. The
    /// program acknowledges one it already ran without running it twice.
    /// One that reached [`SENDS`] greeted connections, each of which ended
    /// without an answer, is given up and shown as refused.
    pub(crate) fn resend(&mut self) -> Vec<ClientMessage> {
        let mut dropped = Vec::new();
        self.pending.retain(|pending| {
            if pending.sends < SENDS {
                true
            } else {
                dropped.push((
                    pending.id,
                    matches!(pending.command, Command::EditQueued { .. }),
                ));
                false
            }
        });
        for (id, edit) in dropped {
            if !edit {
                self.rejection = Some(Rejection::Unsupported);
            }
            self.record_ack(id, Some(Rejection::Unsupported));
        }
        self.pending
            .iter()
            .map(|pending| ClientMessage::Command {
                command: pending.command.clone(),
                id: pending.id,
            })
            .collect()
    }
}
