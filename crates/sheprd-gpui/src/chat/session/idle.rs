//! The person's side of an idle chat: their setting for when its agent
//! sleeps, and waking it as they return.

use super::Session;
use crate::chat::Result;
use sheprd_chat_protocol::{ClientMessage, Command, CommandId};

#[derive(Debug, Default)]
pub(super) struct Idle {
    /// The setting this connection has settled: sent, or found in place.
    settled: Option<u32>,
    engaged: bool,
    /// The person came to the chat and its agent has not been seen awake.
    returned: bool,
    /// The wake sent for that, until the chat answers it.
    waking: Option<CommandId>,
}

impl Idle {
    /// A new connection knows no setting yet.
    pub(super) fn begin(&mut self) {
        self.settled = None;
        // One sent as the last connection dropped may never have arrived.
        self.returned |= self.waking.take().is_some();
    }

    /// The chat answered a command.
    pub(super) fn answered(&mut self, id: CommandId) {
        if self.waking == Some(id) {
            self.waking = None;
        }
    }
}

impl Session {
    /// Sends the setting where the chat has another, once per connection and
    /// change so two desktops that disagree do not argue, and wakes a
    /// sleeping agent when the person comes to its chat, not while it stays
    /// open: a chat left on screen overnight still sleeps.
    pub(in crate::chat) fn sync_idle(
        &mut self,
        minutes: u32,
        engaged: bool,
        mut send: impl FnMut(ClientMessage) -> Result<()>,
    ) {
        if engaged != self.idle.engaged {
            self.idle.engaged = engaged;
            self.idle.returned = engaged;
            self.idle.waking = None;
        }
        if !self.live() || self.transcript.read_only {
            return;
        }
        // Both commands change nothing where the chat already is as asked, so
        // they also go out while its state may be out of date.
        let current = self.catch_up.current();
        if self.idle.settled != Some(minutes)
            && let Some(known) = self.transcript.idle_sleep
            && ((current && known == minutes)
                || self.send_quietly(Command::SetIdleSleep { minutes }, &mut send))
        {
            // Another desktop may change it from here on, and its choice stands.
            self.idle.settled = Some(minutes);
        }
        if !self.idle.returned {
            return;
        }
        if current && !self.transcript.asleep {
            self.idle.returned = false;
        } else if self.send_quietly(Command::Wake, &mut send) {
            self.idle.returned = false;
            self.idle.waking = self.quiet.last().copied();
        }
    }

    /// Clicking in a chat that slept while it stayed on screen.
    pub(in crate::chat) fn returned(&mut self) {
        self.idle.returned |= self.transcript.asleep;
    }

    /// Sends `command`, which nobody waits on, over this connection or not
    /// at all.
    pub(in crate::chat) fn tell(
        &mut self,
        command: Command,
        send: impl FnOnce(ClientMessage) -> Result<()>,
    ) {
        if self.live() {
            self.send_quietly(command, send);
        }
    }

    /// Sends what an older program may refuse without showing the refusal.
    pub(super) fn send_quietly(
        &mut self,
        command: Command,
        send: impl FnOnce(ClientMessage) -> Result<()>,
    ) -> bool {
        let id = CommandId::random();
        let sent = send(ClientMessage::Command { command, id }).is_ok();
        if sent {
            if self.quiet.len() >= super::MAX_PENDING {
                self.quiet.remove(0);
            }
            self.quiet.push(id);
        }
        sent
    }
}

#[cfg(test)]
mod tests;
