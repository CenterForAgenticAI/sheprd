//! The prompt a conversation started from, which a long chat no longer holds
//! once its newest entries push it out. The outline names it, cut to a line;
//! this fetches its one entry, so the whole of it can be shown without paging
//! back everything between.

use super::{HistoryState, Session};
use sheprd_chat_protocol::{
    ClientMessage, Command, CommandId, Entry, EntryId, EntryKind, OutlineTurn,
};

/// A conversation's first prompt.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FirstPrompt<'a> {
    /// The whole entry, loaded or fetched on its own.
    Entry(&'a Entry),
    /// Only its first words, until the entry comes.
    Named(&'a OutlineTurn),
}

impl FirstPrompt<'_> {
    pub(crate) fn id(&self) -> EntryId {
        match self {
            Self::Entry(entry) => entry.id,
            Self::Named(turn) => turn.id,
        }
    }
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Unknown,
    Asked(CommandId, EntryId),
    /// The program had no such prompt: its first words are all there is.
    Refused,
    Fetched(Entry),
}

#[derive(Debug, Default)]
pub(in crate::chat) struct Fetch(State);

impl Fetch {
    /// The connection ended: a request without its answer is made again.
    pub(in crate::chat) fn lost(&mut self) {
        if matches!(self.0, State::Asked(..)) {
            self.0 = State::Unknown;
        }
    }

    /// The message that asks for the prompt `id` alone, once.
    pub(in crate::chat) fn request(&mut self, id: EntryId) -> Option<ClientMessage> {
        if !matches!(self.0, State::Unknown) {
            return None;
        }
        let before = EntryId(id.0.checked_add(1)?);
        let command = CommandId::random();
        self.0 = State::Asked(command, id);
        Some(ClientMessage::Command {
            command: Command::LoadHistory { before, limit: 1 },
            id: command,
        })
    }

    /// Whether `command` was this request, whose page is `entries`.
    pub(in crate::chat) fn receive(
        &mut self,
        command: CommandId,
        entries: &mut Vec<Entry>,
    ) -> bool {
        let State::Asked(asked, id) = self.0 else {
            return false;
        };
        if asked != command {
            return false;
        }
        self.0 = entries
            .pop()
            .filter(|entry| entry.id == id && matches!(entry.kind, EntryKind::User { .. }))
            .map_or(State::Refused, State::Fetched);
        true
    }

    /// Whether `command` was this request, answered without a page.
    pub(in crate::chat) fn refused(&mut self, command: CommandId) -> bool {
        let asked = matches!(self.0, State::Asked(asked, _) if asked == command);
        if asked {
            self.0 = State::Refused;
        }
        asked
    }

    pub(in crate::chat) fn entry(&self, id: EntryId) -> Option<&Entry> {
        match &self.0 {
            State::Fetched(entry) if entry.id == id => Some(entry),
            _ => None,
        }
    }
}

impl Session {
    /// The prompt the conversation started from, once it is known. The
    /// oldest prompt held is not it while older entries may be missing.
    pub(crate) fn first_prompt(&self) -> Option<FirstPrompt<'_>> {
        if self.history_state == HistoryState::Complete {
            return self
                .transcript
                .entries
                .iter()
                .find(|entry| matches!(entry.kind, EntryKind::User { .. }))
                .map(FirstPrompt::Entry);
        }
        let turn = self
            .outline
            .known()
            .then(|| self.outline.before(None).next())??;
        Some(
            self.transcript
                .entry(turn.id)
                .or_else(|| self.outline.first.entry(turn.id))
                .map_or(FirstPrompt::Named(turn), FirstPrompt::Entry),
        )
    }

    /// Asks, once, for the whole first prompt while only its first words
    /// are known.
    pub(crate) fn request_first_prompt(&mut self) -> Option<ClientMessage> {
        if !self.live() {
            return None;
        }
        let Some(FirstPrompt::Named(turn)) = self.first_prompt() else {
            return None;
        };
        let id = turn.id;
        self.outline.first.request(id)
    }
}
