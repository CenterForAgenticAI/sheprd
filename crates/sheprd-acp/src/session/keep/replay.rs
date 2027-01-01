//! Provider history can start partway through a segment. The first equal
//! prompt is not necessarily the one shown. Only publish an original ID
//! when the earliest and latest ordered alignments agree on that ID.

use super::{BTreeMap, BTreeSet, Entry, EntryId, EntryKind, same_entry};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub(super) struct Cursor {
    /// Initial history is marked for another write when the session opens.
    /// Never reconsider an ambiguous prompt against a depleted candidate set.
    display: Option<EntryId>,
    /// A later batch of ACP updates must not match an earlier saved turn.
    saved: Option<EntryId>,
}

struct Prompt<'a> {
    entry: &'a Entry,
    text: &'a str,
    reply: Option<&'a str>,
}

fn prompts<'a>(entries: impl Iterator<Item = &'a Entry>) -> Vec<Prompt<'a>> {
    let mut result = Vec::new();
    let mut pending: Option<&mut Prompt<'_>> = None;
    for entry in entries {
        match &entry.kind {
            EntryKind::User { text, .. } => {
                result.push(Prompt {
                    entry,
                    text,
                    reply: None,
                });
                pending = result.last_mut();
            }
            EntryKind::Agent { text } => {
                if let Some(prompt) = pending.take() {
                    prompt.reply = Some(text);
                }
            }
            EntryKind::Turn(_) | EntryKind::Handoff(_) => pending = None,
            _ => {}
        }
    }
    result
}

impl Cursor {
    pub(super) fn align<'a>(
        &mut self,
        saved: &[Entry],
        unverified: &BTreeSet<EntryId>,
        entries: impl Iterator<Item = &'a Entry>,
    ) -> BTreeMap<EntryId, EntryId> {
        let mut matches = BTreeMap::new();
        let mut replay = prompts(entries.filter(|e| self.display.is_none_or(|id| e.id > id)));
        let Some(last) = replay.last() else {
            return matches;
        };
        self.display = Some(last.entry.id);

        let originals = prompts(
            saved
                .iter()
                .filter(|e| self.saved.is_none_or(|id| e.id > id) && !unverified.contains(&e.id)),
        );
        let mut counts = HashMap::new();
        for prompt in &originals {
            *counts.entry(prompt.text).or_insert(0usize) += 1;
        }
        // An interrupted turn can introduce a new prompt with no original.
        // It will be kept as unverified, without shifting other identities.
        replay.retain(|p| counts.contains_key(p.text));
        // A distinct reply can disambiguate identical prompts. If one side
        // lacks a reply, keep that candidate until order alone rules it out.
        let agrees = |saved: &Prompt<'_>, shown: &Prompt<'_>| {
            same_entry(saved.entry, shown.entry)
                && (counts.get(shown.text) == Some(&1)
                    || saved.reply.zip(shown.reply).is_none_or(|(a, b)| a == b))
        };
        let mut forward = originals.iter();
        let mut earliest = Vec::with_capacity(replay.len());
        for shown in &replay {
            let Some(first) = forward.find(|p| agrees(p, shown)) else {
                return matches;
            };
            earliest.push(first.entry.id);
        }
        let mut backward = originals.iter().rev();
        for (shown, first) in replay.iter().zip(earliest).rev() {
            let Some(last) = backward.find(|p| agrees(p, shown)) else {
                return BTreeMap::new();
            };
            if first == last.entry.id {
                matches.insert(shown.entry.id, first);
            }
        }
        if let Some((_, id)) = matches.last_key_value() {
            self.saved = Some(*id);
        }
        matches
    }
}
