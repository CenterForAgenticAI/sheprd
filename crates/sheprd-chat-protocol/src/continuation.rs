//! A move is fenced by the same private thread directory and writer lock as
//! restore. The wire can only ask ACP to re-read this decision, never set it.
use crate::{
    Entry, EntryId, EntryKind, Status, Transcript,
    thread::{Error, ThreadId, Withdrawals},
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Fence {
    Preparing {
        job: Uuid,
        last: EntryId,
    },
    Moved {
        job: Uuid,
        target: String,
        pane: String,
        confirmed: bool,
    },
    Receiving {
        job: Uuid,
        history: Vec<Entry>,
        #[serde(default)]
        withdrawals: Withdrawals,
    },
    /// Activated, but still waiting for the first local prompt. Retain
    /// quoted context across a restart until the provider accepts it.
    Arrived {
        job: Uuid,
        history: Vec<Entry>,
        #[serde(default)]
        withdrawals: Withdrawals,
    },
}

pub fn path(dir: &Path, id: ThreadId) -> PathBuf {
    dir.join(format!("{id}.move"))
}

pub fn read(dir: &Path, id: ThreadId) -> Result<Option<Fence>, Error> {
    match crate::private::read_up_to(&path(dir, id), 1024 * 1024) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        data => Ok(Some(serde_json::from_slice(&data?)?)),
    }
}

pub fn store(dir: &Path, id: ThreadId, fence: Option<&Fence>) -> Result<(), Error> {
    if let Some(value) = fence {
        crate::private::write(dir, &path(dir, id), &serde_json::to_vec(value)?)?;
    } else {
        fs::remove_file(path(dir, id))?;
    }
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

pub fn idle(t: &Transcript) -> bool {
    t.status == Status::Idle
        && t.turn.is_none()
        && t.permissions.is_empty()
        && t.auth.is_none()
        && t.queued.is_empty()
        && t.still_running() == 0
        && t.delegation.is_none()
        && t.thread.is_some()
}

/// The typed part of a saved prompt, excluding each trailing attachment
/// line. Older transcripts can contain bare paths. If the count exceeds
/// the available lines, there is no safe prompt to extract.
pub fn prompt_text(mut text: &str, files: usize) -> Option<&str> {
    for _ in 0..files {
        text = text.rsplit_once('\n')?.0;
    }
    Some(text)
}

/// Only text which the user actually saw. No prompt notes, tools, images,
/// attachment paths or guest prompts. Keep whole messages within both caps.
pub fn excerpt(entries: &[Entry]) -> (usize, Vec<Entry>) {
    excerpt_for_move(entries, &Withdrawals::default())
}

/// Prefer withdrawn requests to ordinary tail messages, but never relax
/// privacy or size restrictions to include one.
pub fn excerpt_for_move(entries: &[Entry], withdrawals: &Withdrawals) -> (usize, Vec<Entry>) {
    let mut messages = entries
        .iter()
        .filter_map(|e| {
            let kind = match &e.kind {
                EntryKind::User {
                    text,
                    files,
                    guest: None,
                    ..
                } => EntryKind::User {
                    text: prompt_text(text, *files)?.to_owned(),
                    files: 0,
                    guest: None,
                    note: None,
                },
                EntryKind::Agent { text } => EntryKind::Agent { text: text.clone() },
                _ => return None,
            };
            Some(Entry { id: e.id, kind })
        })
        .collect::<Vec<_>>();
    let total = messages.len();
    let mut left = crate::handoff::BUDGET - 1024;
    let mut take = |e: &Entry| {
        let len = match &e.kind {
            EntryKind::User { text, .. } | EntryKind::Agent { text } => {
                text.len() + text.matches('\n').count() * crate::handoff::QUOTED.len()
            }
            _ => return false,
        };
        if len == 0 || len > crate::handoff::ENTRY_CAP - 64 || len + 64 > left {
            return false;
        }
        left -= len + 64;
        true
    };
    let first = messages
        .iter()
        .position(|e| matches!(e.kind, EntryKind::User { .. }))
        .map(|i| messages.remove(i))
        .filter(&mut take);
    let withdrawn: Vec<_> = messages
        .extract_if(.., |entry| {
            matches!(entry.kind, EntryKind::User { .. }) && withdrawals.contains(entry.id)
        })
        .collect();
    let mut selected: Vec<_> = withdrawn
        .into_iter()
        .rev()
        .chain(messages.into_iter().rev())
        .filter(take)
        .take(127)
        .collect();
    selected.extend(first);
    selected.sort_by_key(|e| e.id);
    (total, selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_only_or_inconsistent_prompts_do_not_expose_attachment_lines() {
        assert_eq!(prompt_text("📎 file", 1), None);
        assert_eq!(prompt_text("📎 first\n📎 second", 2), None);
        assert_eq!(prompt_text("one\ntwo", usize::MAX), None);
        assert_eq!(prompt_text("first\nlast", 0), Some("first\nlast"));
    }

    #[test]
    fn history_filters_private_context_and_keeps_the_first_prompt() {
        let mut entries = vec![
            Entry {
                id: EntryId(1),
                kind: EntryKind::User {
                    text: "hello\n/private/attachment".into(),
                    files: 1,
                    note: Some("private".into()),
                    guest: None,
                },
            },
            Entry {
                id: EntryId(2),
                kind: EntryKind::Thought {
                    text: "private".into(),
                },
            },
        ];
        for id in 3..100 {
            entries.push(Entry {
                id: EntryId(id),
                kind: EntryKind::Agent {
                    text: "x".repeat(2048),
                },
            });
        }
        let (total, history) = excerpt(&entries);
        assert_eq!(total, 98);
        assert!(history.len() < total);
        assert_eq!(history[0].id, EntryId(1));
        assert_eq!(history.last().map(|e| e.id), Some(EntryId(99)));
        assert!(!format!("{history:?}").contains("private"));
    }

    #[test]
    fn moves_keep_withdrawn_prompts_ahead_of_the_tail_and_still_pass_receiver_validation() {
        let mut entries: Vec<_> = (1..=180)
            .map(|n| Entry {
                id: EntryId(n),
                kind: EntryKind::User {
                    text: format!("task {n}"),
                    files: 0,
                    note: Some("private".into()),
                    guest: None,
                },
            })
            .collect();
        // This message cannot fit in the space left by a full tail of
        // large replies, even when there are fewer than 127 of them.
        if let EntryKind::User { text, .. } = &mut entries[2].kind {
            *text = "replace the logo".repeat(140);
        }
        let mut withdrawals = Withdrawals::default();
        withdrawals.record(Some(EntryId(3)));
        withdrawals.pending = false;
        for size in [10, 2000] {
            for entry in &mut entries[3..] {
                entry.kind = EntryKind::Agent {
                    text: "x".repeat(size),
                };
            }
            let (_, ordinary) = excerpt(&entries);
            assert!(!ordinary.iter().any(|e| e.id == EntryId(3)));
            let (_, moved) = excerpt_for_move(&entries, &withdrawals);
            assert_eq!(moved[0].id, EntryId(1));
            assert!(moved.iter().any(|e| e.id == EntryId(3)));
            assert_eq!(moved.last().map(|e| e.id), Some(EntryId(180)));
            assert_eq!(excerpt(&moved).1, moved);
            assert!(!format!("{moved:?}").contains("private"));
        }
    }
}
