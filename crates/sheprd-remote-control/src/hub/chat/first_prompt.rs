//! What a chat was started with, for phones: the live window of a long chat
//! no longer holds it, and paging back to it would send every picture and
//! tool result between. This asks the chat's program for its oldest entries
//! over the local socket and keeps only the prompt.

use super::Chat;
use crate::hub::Result;
use sheprd_chat_protocol::{Entry, EntryId, EntryKind, assist::typed};

/// Where the search starts. A chat Sheprd runs numbers its entries from 1,
/// and only the agent's opening notices come before the first prompt, which
/// is never trimmed, so its first page is here.
const OLDEST: EntryId = EntryId(16);
const PAGE: u32 = 16;
/// An observed chat numbers its entries by where they are in the agent's
/// log, so they can start anywhere: how much further each step looks.
const STEP: u64 = 16;
/// Pages read before giving up: enough to step over every id, then to halve
/// the way back to the oldest.
const MAX_PAGES: usize = 64;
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

/// A page with entries still unread before it.
struct Later {
    /// Its first entry, and the boundary it was read back from.
    first: u64,
    end: u64,
    /// Its oldest prompt.
    prompt: Option<FirstPrompt>,
}

impl Chat {
    /// The chat's first prompt, or none when its program does not have it.
    ///
    /// Pages only read back from an id, so this looks ever further until it
    /// meets entries, then halves the way back to the oldest prompt.
    pub(crate) async fn first_prompt(&self, epoch: uuid::Uuid) -> Result<Option<FirstPrompt>> {
        let mut before = OLDEST;
        // No prompt is below this id.
        let mut clear = 0;
        // Nearest last: each starts before the ones under it.
        let mut later: Vec<Later> = Vec::new();
        let mut trimmed = false;
        // Of a log whose start is gone, the oldest prompt left is not the
        // first. A chat Sheprd runs keeps its first one.
        let first = |prompt: FirstPrompt, trimmed: bool| {
            Ok(Some(prompt).filter(|prompt| !trimmed || prompt.id < OLDEST))
        };
        for _ in 0..MAX_PAGES {
            let page = self.history_page(epoch, before, PAGE).await?;
            trimmed |= !page.has_more && page.trimmed;
            let prompt = oldest(&page.entries);
            match page.entries.first() {
                Some(entry) if page.has_more && entry.id.0 > clear => {
                    later.push(Later {
                        first: entry.id.0,
                        end: before.0,
                        prompt,
                    });
                }
                None if page.has_more => return Ok(None),
                // Read back to what is clear.
                _ => match prompt {
                    Some(prompt) => return first(prompt, trimmed),
                    None => clear = before.0,
                },
            }
            while let Some(page) = later.pop_if(|page| page.first <= clear) {
                match page.prompt {
                    Some(prompt) => return first(prompt, trimmed),
                    None => clear = clear.max(page.end),
                }
            }
            before = EntryId(match later.last() {
                None if clear == u64::MAX => return Ok(None),
                None => clear.max(1).saturating_mul(STEP),
                Some(page) if page.first - clear <= u64::from(PAGE) => page.first,
                Some(page) => clear + (page.first - clear) / 2,
            });
        }
        // The start was not reached: this may not be the first.
        Ok(None)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;
