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
    /// `transcript`. One that is not `current` was missed while the
    /// connection was down, so when it came says nothing of when it was
    /// posted.
    pub(super) fn record(
        &mut self,
        change: &Change,
        transcript: &Transcript,
        current: bool,
        now_ms: u64,
    ) {
        let entry = match change {
            Change::Push { entry } => Some(entry),
            Change::Append { id, .. } => transcript.entry(*id),
            // A mirrored reply grows by being replaced. A tool call's new
            // status, or a prompt's, posts nothing.
            Change::Replace { entry }
                if matches!(
                    entry.kind,
                    EntryKind::Agent { .. } | EntryKind::Thought { .. }
                ) =>
            {
                Some(entry)
            }
            Change::Truncate { .. } => return self.keep(&transcript.entries),
            _ => None,
        };
        // An agent that starts replays its past messages; what the program
        // itself says meanwhile is new.
        if let Some(entry) = entry
            && (transcript.status != Status::Starting
                || matches!(entry.kind, EntryKind::Notice { .. } | EntryKind::Handoff(_)))
        {
            if current {
                self.0.insert(entry.id, now_ms);
            } else {
                self.forget(entry.id);
            }
        }
    }

    /// Keeps the times of what `next` holds unchanged from `held`. An agent
    /// started again or switched sends its thread's transcript anew; one of
    /// another conversation may reuse the ids.
    pub(super) fn carry(&mut self, held: &Transcript, next: &Transcript, same_epoch: bool) {
        let thread = |transcript: &Transcript| transcript.thread.as_ref().map(|thread| thread.id);
        if !same_epoch && (thread(held).is_none() || thread(held) != thread(next)) {
            return self.0.clear();
        }
        self.0.retain(|id, _| {
            next.entry(*id)
                .is_some_and(|entry| held.entry(*id) == Some(entry))
        });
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
    let at = seen.at(entries.get(index)?.id);
    if at.is_some() {
        return at;
    }
    if starts {
        return match end {
            Some(end) => end
                .ended_ms
                .map(|ended| ended.saturating_sub(end.duration_ms)),
            None => live.map(|turn| turn.started_ms),
        };
    }
    // One that joined a turn is dated by the call the agent made next, else
    // by when that turn ended.
    after
        .iter()
        .take_while(|entry| !matches!(entry.kind, EntryKind::User { .. } | EntryKind::Turn(_)))
        .find_map(started_ms)
        .or_else(|| end?.ended_ms)
}

/// When the last entry was posted: as the program or this window dated it,
/// else the latest time known in its own turn. `None` rather than the time of
/// something older, such as the turn before a notice.
pub(super) fn latest(entries: &[Entry], live: Option<Turn>, seen: &Seen) -> Option<u64> {
    let (last, before) = entries.split_last()?;
    let own = match &last.kind {
        EntryKind::Turn(summary) => return summary.ended_ms.or_else(|| seen.at(last.id)),
        _ => started_ms(last).or_else(|| seen.at(last.id)),
    };
    if own.is_some() {
        return own;
    }
    // Nothing tells how long after a turn that stopped these came.
    if live.is_none()
        && matches!(
            last.kind,
            EntryKind::User { .. } | EntryKind::Notice { .. } | EntryKind::Handoff(_)
        )
    {
        return None;
    }
    let dated = before
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry.kind, EntryKind::Turn(_)))
        // A running turn may hold several prompts, one that stopped is read
        // back to its last.
        .take_while(|entry| live.is_some() || !matches!(entry.kind, EntryKind::User { .. }))
        .find_map(|entry| started_ms(entry).or_else(|| seen.at(entry.id)));
    // A turn cut short leaves no end, so what came before may be older.
    dated.max(live.map(|turn| turn.started_ms))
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
