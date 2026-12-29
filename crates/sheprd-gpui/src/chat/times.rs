//! When what the chat shows was posted. The program dates turns and tool
//! calls only, so the window notes when each other entry reached it live,
//! and reads the rest from the turn around it.

use super::session::Session;
use sheprd_chat_protocol::{Change, Entry, EntryId, EntryKind, Status, Transcript, Turn};
use std::collections::HashMap;

/// When entries last grew while this window watched, by its own clock.
#[derive(Debug, Default)]
pub(crate) struct Seen(HashMap<EntryId, u64>);

impl Seen {
    /// Notes the entry `change` added or wrote to, once applied to
    /// `transcript`.
    pub(super) fn record(&mut self, change: &Change, transcript: &Transcript, now_ms: u64) {
        let id = match change {
            // An agent that starts replays its past messages.
            _ if transcript.status == Status::Starting => return,
            Change::Push { entry } => entry.id,
            Change::Append { id, .. } => *id,
            Change::Truncate { .. } => return self.keep(&transcript.entries),
            _ => return,
        };
        self.0.insert(id, now_ms);
    }

    /// Forgets the entries that are gone.
    pub(super) fn keep(&mut self, entries: &[Entry]) {
        self.0
            .retain(|id, _| entries.binary_search_by_key(id, |entry| entry.id).is_ok());
    }

    /// Forgets `id`, which changed while nobody watched.
    pub(super) fn forget(&mut self, id: EntryId) {
        self.0.remove(&id);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn at(&self, id: EntryId) -> Option<u64> {
        self.0.get(&id).copied()
    }
}

/// When the prompt at `index` was posted. `starts` says it opened its turn,
/// rather than joining one already running; `live` is the running turn.
pub(super) fn posted(
    entries: &[Entry],
    index: usize,
    starts: bool,
    live: Option<Turn>,
    seen: &Seen,
) -> Option<u64> {
    let after = entries.get(index + 1..).unwrap_or_default();
    let end = after.iter().find_map(|entry| match &entry.kind {
        EntryKind::Turn(summary) => Some(summary),
        _ => None,
    });
    if starts {
        let started = match end {
            Some(end) => end
                .ended_ms
                .map(|ended| ended.saturating_sub(end.duration_ms)),
            None => live.map(|turn| turn.started_ms),
        };
        return started.or_else(|| seen.at(entries.get(index)?.id));
    }
    // One that joined a turn is dated by when it came, else by the call the
    // agent made next, else by when that turn ended.
    seen.at(entries.get(index)?.id)
        .or_else(|| {
            after
                .iter()
                .take_while(|entry| {
                    !matches!(entry.kind, EntryKind::User { .. } | EntryKind::Turn(_))
                })
                .find_map(started_ms)
        })
        .or_else(|| end?.ended_ms)
}

/// When the last entry was posted: as this window saw it, else the latest
/// time the transcript has for its turn.
pub(super) fn latest(entries: &[Entry], live: Option<Turn>, seen: &Seen) -> Option<u64> {
    let last = entries.last()?;
    if !matches!(last.kind, EntryKind::Turn(_) | EntryKind::Tool(_))
        && let Some(at) = seen.at(last.id)
    {
        return Some(at);
    }
    for entry in entries.iter().rev() {
        if let EntryKind::Turn(summary) = &entry.kind {
            return summary.ended_ms;
        }
        if let Some(at) = started_ms(entry).or_else(|| seen.at(entry.id)) {
            return Some(at);
        }
        // Nothing since the last turn's end is dated, so what is running
        // began at the prompt that follows it.
        if let Some(turn) = live
            && matches!(entry.kind, EntryKind::User { .. })
        {
            return Some(turn.started_ms);
        }
    }
    None
}

fn started_ms(entry: &Entry) -> Option<u64> {
    match &entry.kind {
        EntryKind::Tool(tool) => tool.started_ms,
        _ => None,
    }
}

impl Session {
    /// When the last entry was posted, as far as this window can tell.
    pub(crate) fn latest_ms(&self) -> Option<u64> {
        let transcript = self.transcript();
        latest(&transcript.entries, transcript.turn, &self.seen)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
