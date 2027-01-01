//! The turns updates Sheprd sent woke, told apart from the person's: each
//! starts with a line in place of a prompt nobody typed, and runs of them
//! that say only that more checks passed fold into the last one's line, as
//! iOS `UpdateTurns` and Android's fold them.
//!
//! Folded entries keep their rows, drawn empty, as [`super::earlier`]'s do,
//! so an entry's index stays its row's.

use super::times::{Seen, posted};
use sheprd_chat_protocol::{
    Automatic, Digest, Entry, EntryId, EntryKind, Mark, ToolContent, ToolKind, Turn, TurnEnd,
    excerpt::one_line,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Characters of a reply shown in an opened run.
const MAX_REPLY: usize = 240;

/// What the agent said to one update of a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    pub(crate) ended_ms: Option<u64>,
    pub(crate) text: String,
}

/// The line an update's turn starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UpdateLine {
    pub(crate) digest: Digest,
    /// Each turn's reply, oldest first, when the line stands for several.
    pub(crate) replies: Vec<Reply>,
    /// When the first and the last of its updates were posted.
    pub(crate) from_ms: Option<u64>,
    pub(crate) to_ms: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Updates {
    lines: BTreeMap<EntryId, UpdateLine>,
    /// Each entry folded away, to the update whose line stands for it.
    folded: BTreeMap<EntryId, EntryId>,
    /// Ends of turns whose line says all their summary would.
    quiet: BTreeSet<EntryId>,
    /// Updates whose whole text shows.
    full: HashSet<EntryId>,
    /// Digests by entry and revision, as each sync asks for all of them.
    digests: HashMap<EntryId, (u64, Option<Digest>)>,
}

/// A run of turns that say only that more checks passed.
struct Run<'a> {
    about: String,
    turns: Vec<&'a [Entry]>,
}

impl Updates {
    pub(crate) fn line(&self, id: EntryId) -> Option<&UpdateLine> {
        self.lines.get(&id)
    }

    /// The update whose line stands for entry `id`, while that is folded.
    pub(crate) fn folded(&self, id: EntryId) -> Option<EntryId> {
        self.folded.get(&id).copied()
    }

    /// Whether entry `id` is a turn's end its update's line stands for.
    pub(crate) fn quiet(&self, id: EntryId) -> bool {
        self.quiet.contains(&id)
    }

    /// Whether entry `id` draws nothing of its own.
    pub(crate) fn hides(&self, id: EntryId) -> bool {
        self.folded.contains_key(&id) || self.quiet(id)
    }

    /// Every entry [`Self::hides`].
    pub(crate) fn hidden(&self) -> HashSet<EntryId> {
        self.folded.keys().chain(&self.quiet).copied().collect()
    }

    /// Whether the whole text of update `id` shows once it is open.
    pub(crate) fn full(&self, id: EntryId) -> bool {
        self.full.contains(&id)
    }

    fn toggle_full(&mut self, id: EntryId) {
        if !self.full.remove(&id) {
            self.full.insert(id);
        }
    }

    /// Reads `entries` again, `keys` being their revisions, and says which
    /// of them draw differently. An open run that grew stays open under its
    /// new line.
    pub(crate) fn sync(
        &mut self,
        entries: &[Entry],
        keys: &[(EntryId, u64)],
        expanded: &mut HashSet<EntryId>,
        live: Option<Turn>,
        seen: &Seen,
    ) -> Vec<EntryId> {
        let mut digests = HashMap::new();
        for (entry, &(id, revision)) in entries.iter().zip(keys) {
            let EntryKind::User {
                text, guest: None, ..
            } = &entry.kind
            else {
                continue;
            };
            let digest = match self.digests.remove(&id) {
                Some((known, digest)) if known == revision => digest,
                _ => Digest::of(text),
            };
            digests.insert(id, (revision, digest));
        }
        self.digests = digests;
        let lines = std::mem::take(&mut self.lines);
        let folded = std::mem::take(&mut self.folded);
        let quiet = std::mem::take(&mut self.quiet);
        self.read(entries, live, seen);
        for (id, line) in &self.folded {
            // A folded tool call or thought may be open too: only a line's
            // own opening passes on.
            if lines.contains_key(id) && expanded.remove(id) {
                expanded.insert(*line);
            }
        }
        self.full.retain(|id| self.lines.contains_key(id));
        let mut changed: Vec<EntryId> = folded
            .keys()
            .filter(|id| !self.folded.contains_key(id))
            .chain(self.folded.keys().filter(|id| !folded.contains_key(id)))
            .chain(quiet.symmetric_difference(&self.quiet))
            .chain(
                self.lines
                    .iter()
                    .filter(|(id, line)| lines.get(id) != Some(line))
                    .map(|(id, _)| id),
            )
            .copied()
            .collect();
        changed.sort_unstable();
        changed.dedup();
        changed
    }

    fn read(&mut self, entries: &[Entry], live: Option<Turn>, seen: &Seen) {
        let is_prompt = |entry: &Entry| matches!(entry.kind, EntryKind::User { .. });
        let mut run: Option<Run<'_>> = None;
        // Whether the turn before ended, so the next prompt starts one of
        // its own rather than joining it.
        let mut ended = true;
        let mut start = 0;
        while start < entries.len() {
            let end = entries[start + 1..]
                .iter()
                .position(is_prompt)
                .map_or(entries.len(), |next| start + 1 + next);
            let index = std::mem::replace(&mut start, end);
            let turn = &entries[index..end];
            let starts = ended;
            ended = turn
                .iter()
                .any(|entry| matches!(entry.kind, EntryKind::Turn(_)));
            let prompt = turn[0].id;
            let digest = self
                .digests
                .get(&prompt)
                .and_then(|(_, digest)| digest.clone());
            let Some(digest) = digest else {
                self.close(run.take());
                continue;
            };
            let passing = digest.passing.clone();
            let at = posted(entries, index, starts, live, seen);
            self.lines.insert(
                prompt,
                UpdateLine {
                    digest,
                    replies: Vec::new(),
                    from_ms: at,
                    to_ms: at,
                },
            );
            let plain = starts && is_plain(turn);
            if plain {
                self.quiet.extend(
                    turn.iter()
                        .filter(|entry| matches!(entry.kind, EntryKind::Turn(_)))
                        .map(|entry| entry.id),
                );
            }
            let Some(passing) = passing.filter(|_| plain) else {
                self.close(run.take());
                continue;
            };
            match &mut run {
                Some(run) if run.about == passing.about => run.turns.push(turn),
                _ => {
                    self.close(run.take());
                    run = Some(Run {
                        about: passing.about,
                        turns: vec![turn],
                    });
                }
            }
        }
        self.close(run);
    }

    /// Folds `run` into the line of its last turn.
    fn close(&mut self, run: Option<Run<'_>>) {
        let Some(Run { turns, .. }) = run else {
            return;
        };
        let Some((last, earlier)) = turns
            .split_last()
            .filter(|(_, earlier)| !earlier.is_empty())
        else {
            return;
        };
        let id = last[0].id;
        let count: usize = turns
            .iter()
            .filter_map(|turn| self.lines.get(&turn[0].id)?.digest.passing.as_ref())
            .map(|passing| passing.count)
            .sum();
        let from_ms = turns
            .iter()
            .find_map(|turn| self.lines.get(&turn[0].id)?.from_ms);
        for turn in earlier {
            self.lines.remove(&turn[0].id);
            for entry in *turn {
                self.quiet.remove(&entry.id);
                self.folded.insert(entry.id, id);
            }
        }
        if let Some(line) = self.lines.get_mut(&id) {
            if let Some(passing) = &mut line.digest.passing {
                passing.count = count;
                line.digest.text = passing.line();
            }
            line.from_ms = from_ms;
            line.replies = turns
                .iter()
                .map(|turn| Reply {
                    ended_ms: ended_ms(turn),
                    text: reply(turn),
                })
                .collect();
        }
    }
}

impl UpdateLine {
    /// When it was posted: `17:57`, or `17:42 – 17:52` for several.
    pub(crate) fn time(&self) -> Option<String> {
        let to = super::text::clock(self.to_ms?)?;
        Some(match self.from_ms.and_then(super::text::clock) {
            Some(from) if from != to => format!("{from} \u{2013} {to}"),
            _ => to,
        })
    }

    /// The icon that starts it.
    pub(crate) fn icon(&self) -> &'static str {
        match (self.digest.mark, self.digest.kind) {
            (Mark::Passed, _) => "icons/check.svg",
            (Mark::Failed, _) => "icons/close.svg",
            (Mark::Note, Automatic::PullRequests) => "icons/pull-request.svg",
            (Mark::Note, Automatic::Workers) => "icons/fan-out.svg",
            (Mark::Note, Automatic::Cpu | Automatic::Memory) => "icons/cpu.svg",
            (Mark::Note, Automatic::Disk) => "icons/disk.svg",
            (Mark::Note, Automatic::Move) => "icons/teleport.svg",
        }
    }
}

fn ended_ms(turn: &[Entry]) -> Option<u64> {
    turn.iter().rev().find_map(|entry| match &entry.kind {
        EntryKind::Turn(summary) => summary.ended_ms,
        _ => None,
    })
}

/// The start of the last thing the agent said in `turn`, on one line.
fn reply(turn: &[Entry]) -> String {
    turn.iter()
        .rev()
        .find_map(|entry| match &entry.kind {
            EntryKind::Agent { text } => text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with("::")),
            _ => None,
        })
        .map(|line| one_line(&line.replace("**", "").replace('`', ""), MAX_REPLY))
        .unwrap_or_default()
}

/// Whether a turn did nothing its line cannot stand for: it did not fail,
/// change a file, warn, show a picture, or ask the person anything.
fn is_plain(turn: &[Entry]) -> bool {
    turn[1..].iter().all(|entry| match &entry.kind {
        EntryKind::User { .. } | EntryKind::Thought { .. } => true,
        EntryKind::Notice { .. } | EntryKind::Image { .. } | EntryKind::Handoff(_) => false,
        EntryKind::Agent { text } => !draws_more(text),
        EntryKind::Turn(summary) => summary.end == TurnEnd::Done && summary.patch.is_none(),
        EntryKind::Tool(tool) => {
            !tool.is_user_command()
                && !matches!(
                    tool.kind,
                    ToolKind::Edit | ToolKind::Delete | ToolKind::Move
                )
                && !tool.content.iter().any(|content| {
                    matches!(
                        content,
                        ToolContent::Diff { .. } | ToolContent::Image { .. }
                    )
                })
        }
    })
}

/// Whether `text` draws more than words: a fenced block, which may be a page
/// or a component, a picture, a link alone on its line, which may be a
/// video, a card, buttons, or an effect. `::next` suggestions alone draw nothing in the chat.
fn draws_more(text: &str) -> bool {
    ["```", "~~~", "!["].iter().any(|mark| text.contains(mark))
        || text.lines().map(str::trim).any(|line| {
            line.starts_with("::") && !line.starts_with("::next ")
                || line.starts_with('[') && line.ends_with(')')
        })
}

impl super::chats::ChatPane {
    /// Shows the whole text of an open update, or its news again.
    pub(crate) fn toggle_update_full(&mut self, id: EntryId) {
        self.updates.toggle_full(id);
        self.remeasure(id);
    }

    /// The row that stands for the one at `index`: its own, unless its
    /// entry is folded into an update's line.
    pub(crate) fn standing_row(&self, index: usize) -> usize {
        let entries = &self.session.transcript().entries;
        entries
            .get(index)
            .and_then(|entry| self.updates.folded(entry.id))
            .and_then(|line| entries.binary_search_by_key(&line, |entry| entry.id).ok())
            .unwrap_or(index)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
