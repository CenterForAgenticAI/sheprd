//! What waits to be sent to one client.

use crossbeam_channel::{Receiver, Sender, TrySendError, unbounded};
use sheprd_chat_protocol::ServerMessage;

/// Bounded like a bounded channel, without its memory: that reserves every
/// slot up front, a megabyte per client for as long as it is attached.
#[derive(Debug)]
pub(crate) struct Outbox {
    limit: usize,
    sender: Sender<ServerMessage>,
}

impl Outbox {
    /// Holds up to `limit` messages.
    pub(crate) fn new(limit: usize) -> (Self, Receiver<ServerMessage>) {
        let (sender, receiver) = unbounded();
        (Self { limit, sender }, receiver)
    }

    /// Only the session sends, so nothing fills the queue in between.
    #[allow(clippy::result_large_err)]
    pub(crate) fn try_send(
        &self,
        message: ServerMessage,
    ) -> Result<(), TrySendError<ServerMessage>> {
        if self.sender.len() >= self.limit {
            return Err(TrySendError::Full(message));
        }
        self.sender.try_send(message)
    }
}

#[cfg(test)]
impl From<Sender<ServerMessage>> for Outbox {
    fn from(sender: Sender<ServerMessage>) -> Self {
        Self {
            limit: usize::MAX,
            sender,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_chat_protocol::ByeReason;

    fn bye() -> ServerMessage {
        ServerMessage::Bye {
            reason: ByeReason::Exiting,
        }
    }

    #[test]
    fn a_full_or_closed_outbox_refuses_and_a_drained_one_takes_more() {
        let (outbox, receiver) = Outbox::new(2);
        assert!(outbox.try_send(bye()).is_ok());
        assert!(outbox.try_send(bye()).is_ok());
        assert!(matches!(outbox.try_send(bye()), Err(TrySendError::Full(_))));
        assert!(receiver.try_recv().is_ok());
        assert!(outbox.try_send(bye()).is_ok());
        drop(receiver);
        assert!(outbox.try_send(bye()).is_err());
    }
}
