//! The outline of a conversation: one line per prompt with the start of its
//! reply, without the entries between. A client holding only the newest
//! entries draws the whole conversation's timeline from it, and pages back
//! (`Command::LoadHistory`) only to what the person goes to.

use serde::{Deserialize, Serialize};

use crate::{Automatic, Entry, EntryId, EntryKind, Once, WorkerMessage, assist::typed};

/// The most prompts one outline names: the first, then the newest.
pub const MAX_OUTLINE_TURNS: usize = 5_000;
/// The most bytes of replies one outline carries; older prompts past it
/// come without theirs, so the message stays well inside a frame.
pub const MAX_OUTLINE_SUMMARIES: usize = 2 * 1024 * 1024;

/// Characters of a prompt and of its reply.
const LABEL: usize = 240;
/// Characters of a prompt in outlines of programs that do not say who sent it.
const OLD_LABEL: usize = 80;
const SUMMARY: usize = 240;
/// Bytes of a text read for its line, so a long paste costs no more than a
/// short one.
const READ: usize = 1024;

/// One prompt of the conversation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OutlineTurn {
    /// The prompt's entry.
    pub id: EntryId,
    /// The start of what was typed, or of its attachments' names.
    pub label: String,
    /// The start of the reply, empty when none came.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// Whether the person sent this prompt. Older programs only sent the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal: Option<bool>,
}

impl OutlineTurn {
    /// Fall back to the truncated headers for older outlines.
    pub fn is_personal(&self) -> bool {
        self.personal.unwrap_or_else(|| {
            self.label.len() != OLD_LABEL
                || ![
                    Automatic::PullRequests.header(),
                    Automatic::Workers.header(),
                    Automatic::Cpu.header(),
                    Automatic::Move.header(),
                    WorkerMessage::HEADER,
                    Once::HEADER,
                ]
                .iter()
                .any(|header| header.starts_with(&self.label))
        })
    }
}

/// Prompts an outline does not name, between the conversation's first prompt,
/// always kept, and the next one named.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OutlineGap {
    /// The first prompt, which the gap follows.
    pub after: EntryId,
    /// How many were deleted to bound the thread's file; none when the
    /// program that deleted them did not count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<usize>,
    /// How many are kept but past [`MAX_OUTLINE_TURNS`]: paging back brings
    /// them, newest first.
    #[serde(default)]
    pub unnamed: usize,
}

impl OutlineGap {
    /// Whether no prompt is missing.
    pub fn is_empty(&self) -> bool {
        self.unnamed == 0 && self.deleted == Some(0)
    }

    /// How many prompts are missing, when that is known.
    pub fn prompts(&self) -> Option<usize> {
        Some(self.deleted?.saturating_add(self.unnamed))
    }
}

/// The start of `text` on one running line, at most `max` characters, the
/// last an ellipsis when any were left out.
fn line(text: &str, max: usize) -> String {
    let text = text.trim_start();
    let (start, rest) = text.split_at(text.floor_char_boundary(READ));
    // Whitespace alone leaves nothing out, but only as much is read again.
    let more = rest.len() > READ || !rest.trim_start().is_empty();
    let mut line: String = start
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|character| !character.is_control())
        .take(max + 1)
        .collect();
    if more || line.chars().count() > max {
        let kept = line
            .char_indices()
            .nth(max.saturating_sub(1))
            .map_or(line.len(), |(end, _)| end);
        line.truncate(line[..kept].trim_end().len());
        line.push('…');
    }
    line
}

/// Every prompt of `entries`, which are in order, with the start of the
/// reply that followed it.
pub fn turns<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<OutlineTurn> {
    turns_with_briefs(entries, |_, _| false)
}

/// Brief authorship lives outside the entry. Check it before shortening the text.
pub fn turns_with_briefs<'a>(
    entries: impl IntoIterator<Item = &'a Entry>,
    is_brief: impl Fn(EntryId, &str) -> bool,
) -> Vec<OutlineTurn> {
    let mut turns: Vec<OutlineTurn> = Vec::new();
    for entry in entries {
        match &entry.kind {
            EntryKind::User {
                text, files, guest, ..
            } => {
                // A prompt of attachments alone is named by them.
                let label = Some(line(typed(text, *files), LABEL))
                    .filter(|label| !label.is_empty())
                    .unwrap_or_else(|| line(text, LABEL));
                turns.push(OutlineTurn {
                    id: entry.id,
                    personal: Some(
                        guest.is_none()
                            && !text.starts_with(WorkerMessage::HEADER)
                            && !text.starts_with(Once::HEADER)
                            && Automatic::of(text).is_none()
                            && !is_brief(entry.id, text),
                    ),
                    label,
                    summary: String::new(),
                });
            }
            EntryKind::Agent { text } => {
                if let Some(turn) = turns.last_mut().filter(|turn| turn.summary.is_empty()) {
                    turn.summary = line(text, SUMMARY);
                }
            }
            _ => {}
        }
    }
    turns
}

/// Keeps the newest summaries up to `budget` bytes in all.
pub(crate) fn bound_summaries(turns: &mut [OutlineTurn], budget: usize) {
    let mut left = budget;
    for turn in turns.iter_mut().rev() {
        match left.checked_sub(turn.summary.len()) {
            Some(rest) => left = rest,
            None => {
                left = 0;
                turn.summary.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests;
