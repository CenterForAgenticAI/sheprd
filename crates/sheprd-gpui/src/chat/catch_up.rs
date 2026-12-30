//! Whether a connection has brought a chat's transcript up to date.
//!
//! A snapshot does at once. A client that resumes may instead get the changes
//! it missed one by one, and nothing marks the last of them. The program
//! answers a command only after them, so the answer to a harmless one is the
//! mark. A resumed connection asks for it at once, as entries it missed must
//! not take the time they came.
use sheprd_chat_protocol::{ClientMessage, Command, CommandId, EntryId};

#[derive(Debug, Default)]
pub(super) enum CatchUp {
    /// This connection may still be bringing missed changes.
    #[default]
    Behind,
    Asked(CommandId),
    Current,
}

impl CatchUp {
    pub(super) fn current(&self) -> bool {
        matches!(self, Self::Current)
    }

    /// The command whose answer ends the catch-up, once per connection. No
    /// prompt comes before the first entry, so it reads nothing of use; a
    /// program that predates it refuses it, which answers as well.
    pub(super) fn ask(&mut self) -> Option<ClientMessage> {
        if !matches!(self, Self::Behind) {
            return None;
        }
        let id = CommandId::random();
        *self = Self::Asked(id);
        Some(ClientMessage::Command {
            command: Command::LoadOutline { before: EntryId(0) },
            id,
        })
    }

    /// Another command of this connection was answered, which marks the end
    /// as well. One already asked still waits, to know its answer.
    pub(super) fn heard(&mut self) {
        if matches!(self, Self::Behind) {
            *self = Self::Current;
        }
    }

    /// Takes the answer to [`Self::ask`]; whether `id` was one.
    pub(super) fn answered(&mut self, id: CommandId) -> bool {
        let asked = matches!(self, Self::Asked(asked) if *asked == id);
        if asked {
            *self = Self::Current;
        }
        asked
    }
}
