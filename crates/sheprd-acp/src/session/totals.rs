//! How much a transcript holds, kept as it changes: its bounds are looked at
//! on every chunk an agent streams, which must not cost more in a longer
//! chat.

use sheprd_chat_protocol::{Change, Entry, Transcript};

use super::{
    MAX_ENTRIES, MAX_TRANSCRIPT_MEDIA, MAX_TRANSCRIPT_TEXT,
    compact::{entry_media, entry_size},
};

/// The bytes a transcript's entries hold.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Totals {
    pub(super) media: usize,
    pub(super) text: usize,
}

impl Totals {
    /// Counts every entry.
    pub(super) fn of(entries: &[Entry]) -> Self {
        entries.iter().fold(Self::default(), Self::with)
    }

    fn with(self, entry: &Entry) -> Self {
        Self {
            media: self.media + entry_media(entry),
            text: self.text + entry_size(entry),
        }
    }

    /// These without `entries`, which they count.
    pub(super) fn without(self, entries: &[Entry]) -> Self {
        let gone = Self::of(entries);
        Self {
            media: self.media.saturating_sub(gone.media),
            text: self.text.saturating_sub(gone.text),
        }
    }

    /// These once `change` applies to `transcript`, which they count now.
    pub(super) fn after(self, transcript: &Transcript, change: &Change) -> Self {
        match change {
            Change::Push { entry } => self.with(entry),
            Change::Append { text, .. } => Self {
                text: self.text + text.len(),
                ..self
            },
            Change::Replace { entry } => transcript
                .entry(entry.id)
                .map_or(self, |old| self.without(std::slice::from_ref(old)))
                .with(entry),
            Change::Truncate { before } => {
                let entries = &transcript.entries;
                let keep = entries.partition_point(|entry| entry.id < *before);
                self.without(&entries[..keep])
            }
            _ => self,
        }
    }

    /// Whether `entries`, which these count, are within every bound.
    pub(super) fn fit(self, entries: &[Entry]) -> bool {
        debug_assert_eq!(self, Self::of(entries), "a change went uncounted");
        entries.len() <= MAX_ENTRIES && self.within()
    }

    fn within(self) -> bool {
        self.text <= MAX_TRANSCRIPT_TEXT && self.media <= MAX_TRANSCRIPT_MEDIA
    }

    /// [`keep_from`] for the `entries` these count, reading only those it
    /// drops.
    pub(super) fn keep_from(self, entries: &[Entry]) -> usize {
        let mut drop = entries.len().saturating_sub(MAX_ENTRIES);
        let mut kept = self.without(&entries[..drop]);
        while !kept.within() && drop + 1 < entries.len() {
            kept = kept.without(std::slice::from_ref(&entries[drop]));
            drop += 1;
        }
        drop
    }
}

/// The index of the oldest entry a transcript keeps: at most [`MAX_ENTRIES`]
/// and within both byte budgets, but always the newest entry. Live chats and
/// mirrored logs share it so neither can hold more than a snapshot frame.
pub(crate) fn keep_from(entries: &[Entry]) -> usize {
    Totals::of(entries).keep_from(entries)
}
