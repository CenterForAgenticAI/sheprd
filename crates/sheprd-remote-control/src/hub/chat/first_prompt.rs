//! What a chat was started with, for phones: the live window of a long chat
//! no longer holds it, and paging back to it would send every picture and
//! tool result between. This asks the chat's program for its oldest entries
//! over the local socket and keeps only the prompt.

use super::{Chat, HistoryPage};
use crate::hub::Result;
use sheprd_chat_protocol::{Entry, EntryId, EntryKind, assist::typed};

/// The oldest entries asked for first: ids start at 1, and only the agent's
/// opening notices come before the first prompt, which is never trimmed.
const OLDEST: EntryId = EntryId(16);
const PAGE: u32 = 16;
/// Pages read before giving up, should large entries split them.
const MAX_PAGES: usize = 8;
/// Bytes of the prompt a phone gets; it shows only some lines of it.
const MAX_TEXT: usize = 16 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub(crate) struct FirstPrompt {
    /// The prompt's entry, to go to it when the phone has it.
    id: EntryId,
    /// Its typed text, or the names of files sent without any.
    text: String,
}

/// The oldest prompt in `entries`, which are in order.
fn oldest(entries: &[Entry]) -> Option<FirstPrompt> {
    entries.iter().find_map(|entry| {
        let EntryKind::User { text, files, .. } = &entry.kind else {
            return None;
        };
        let words = typed(text, *files).trim();
        let words = if words.is_empty() { text.trim() } else { words };
        let mut shown = words[..words.floor_char_boundary(MAX_TEXT)].to_owned();
        if shown.len() < words.len() {
            shown.push('…');
        }
        Some(FirstPrompt {
            id: entry.id,
            text: shown,
        })
    })
}

impl Chat {
    /// The chat's first prompt, or none when its program does not have it.
    pub(crate) async fn first_prompt(&self, epoch: uuid::Uuid) -> Result<Option<FirstPrompt>> {
        let mut before = OLDEST;
        let mut found = None;
        for _ in 0..MAX_PAGES {
            let HistoryPage {
                entries, has_more, ..
            } = self.history_page(epoch, before, PAGE).await?;
            // An older page may hold an older prompt.
            found = oldest(&entries).or(found);
            match entries.first() {
                Some(first) if has_more && first.id < before => before = first.id,
                _ => return Ok(found),
            }
        }
        // The start was not reached: this may not be the first.
        Ok(None)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;
