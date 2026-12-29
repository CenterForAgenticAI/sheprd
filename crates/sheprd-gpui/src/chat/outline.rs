//! The prompts before the entries a session holds: what the chat program
//! names of them without sending their entries, so the timeline in the left
//! gutter shows the whole conversation before any of it is paged back.

use super::session::first_prompt::Fetch;
use std::collections::BTreeMap;

use sheprd_chat_protocol::{
    ClientMessage, Command, CommandId, Entry, EntryId, EntryKind, OutlineGap, OutlineTurn,
    Transcript, outline,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum State {
    /// Not asked for yet.
    #[default]
    Unknown,
    Asked(CommandId),
    Known,
    /// The program is older than outlines, or only mirrors a transcript.
    Refused,
}

#[derive(Debug, Default)]
pub(crate) struct Outline {
    /// The first prompt's entry, fetched on its own.
    pub(super) first: Fetch,
    /// What the program does not name after the first prompt.
    gap: Option<OutlineGap>,
    revision: u64,
    state: State,
    turns: BTreeMap<EntryId, OutlineTurn>,
}

impl Outline {
    /// Forgets everything: the conversation may be another one now.
    pub(super) fn clear(&mut self) {
        self.first = Fetch::default();
        self.gap = None;
        self.turns.clear();
        self.state = State::Unknown;
        self.revision += 1;
    }

    /// The connection ended: a request without its answer is made again.
    pub(super) fn lost(&mut self) {
        self.first.lost();
        if matches!(self.state, State::Asked(_)) {
            self.state = State::Unknown;
        }
    }

    /// The message that asks for the prompts before `before`, once.
    pub(super) fn request(&mut self, before: EntryId) -> Option<ClientMessage> {
        if self.state != State::Unknown {
            return None;
        }
        let id = CommandId::random();
        self.state = State::Asked(id);
        Some(ClientMessage::Command {
            command: Command::LoadOutline { before },
            id,
        })
    }

    pub(super) fn receive(
        &mut self,
        id: CommandId,
        turns: Vec<OutlineTurn>,
        gap: Option<OutlineGap>,
    ) -> bool {
        if self.state != State::Asked(id) {
            return false;
        }
        self.state = State::Known;
        self.gap = gap;
        self.turns
            .extend(turns.into_iter().map(|turn| (turn.id, turn)));
        self.revision += 1;
        true
    }

    /// Whether `id` was this outline's request, answered without one.
    pub(super) fn refused(&mut self, id: CommandId) -> bool {
        let asked = self.state == State::Asked(id);
        if asked {
            self.state = State::Refused;
        }
        asked || self.first.refused(id)
    }

    /// History pages carry entries without brief metadata. Keep the authorship
    /// already reported for those entries by the saved outline.
    pub(super) fn loaded(&self, transcript: &Transcript, entries: &[Entry]) -> Vec<OutlineTurn> {
        outline::turns_with_briefs(entries, |id, _| {
            transcript.brief(id).is_some()
                || self
                    .turns
                    .get(&id)
                    .is_some_and(|turn| turn.personal == Some(false))
        })
    }

    /// The transcript is about to lose those before `before`: their prompts stay.
    pub(super) fn keep(&mut self, transcript: &Transcript, before: EntryId) {
        let entries = &transcript.entries;
        let end = entries.partition_point(|entry| entry.id < before);
        // A long turn drops many entries and no prompt.
        let Some(first) = entries[..end]
            .iter()
            .position(|entry| matches!(entry.kind, EntryKind::User { .. }))
        else {
            return;
        };
        self.turns.extend(
            self.loaded(transcript, &entries[first..])
                .into_iter()
                .take_while(|turn| turn.id < before)
                .map(|turn| (turn.id, turn)),
        );
        self.revision += 1;
    }

    /// The prompts before `first`, the oldest entry held, oldest first.
    pub(crate) fn before(
        &self,
        first: Option<EntryId>,
    ) -> impl DoubleEndedIterator<Item = &OutlineTurn> {
        self.turns
            .range(..first.unwrap_or(EntryId(u64::MAX)))
            .map(|(_, turn)| turn)
    }

    /// What is missing after the first prompt with `entries` held, which may
    /// hold prompts the program did not name by now.
    pub(crate) fn gap(&self, entries: &[Entry]) -> Option<OutlineGap> {
        use std::ops::Bound::{Excluded, Unbounded};
        let mut gap = self.gap?;
        if gap.unnamed > 0 {
            // Those not named come before the first one named after the gap.
            let end = self
                .turns
                .range((Excluded(gap.after), Unbounded))
                .next()
                .map_or(EntryId(u64::MAX), |(id, _)| *id);
            let held = entries
                .iter()
                .skip_while(|entry| entry.id <= gap.after)
                .take_while(|entry| entry.id < end)
                .filter(|entry| matches!(entry.kind, EntryKind::User { .. }))
                .count();
            gap.unnamed = gap.unnamed.saturating_sub(held);
        }
        (!gap.is_empty()).then_some(gap)
    }

    pub(crate) fn contains(&self, id: EntryId) -> bool {
        self.turns.contains_key(&id)
    }

    /// Whether the program named every prompt before those held.
    pub(crate) fn known(&self) -> bool {
        self.state == State::Known
    }

    /// Differs whenever the turns may.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}
