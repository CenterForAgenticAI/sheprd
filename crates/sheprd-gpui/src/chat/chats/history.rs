//! Requesting older pages of a chat's kept on-disk thread from `sheprd-acp`.

use super::{super::session::HistoryState, ChatPane};
use gpui::{ListOffset, px};
use sheprd_chat_protocol::{EntryId, EntryKind, thread::MAX_HISTORY_PAGE_ENTRIES};

/// Entries requested per backward page so each prepend stays fast to lay out.
pub(super) const HISTORY_PAGE_LIMIT: u32 = 100;

/// Entries requested per page on the way to a prompt far back: the most the
/// program sends, since nobody reads the pages between.
const SEEK_PAGE_LIMIT: u32 = MAX_HISTORY_PAGE_ENTRIES as u32;

/// Scroll proximity to the top row that triggers proactive prefetching once the
/// user has scrolled away from the live tail, keeping scrolling stall-free.
const AUTO_LOAD_TOP_ROWS: usize = 24;

impl ChatPane {
    /// One click can span a long reply. Keep speculative scrolling and
    /// timeline seeks independent of this bounded series of requests.
    pub(in crate::chat) fn load_to_prompt(&mut self) {
        self.load_prompt_page(32);
    }

    fn load_prompt_page(&mut self, pages: u8) -> bool {
        if !self.load_earlier_history(HISTORY_PAGE_LIMIT) {
            return false;
        }
        if let Some(first) = self.session.transcript().entries.first() {
            self.prompt_page = Some((first.id, pages - 1));
        }
        true
    }

    /// Inspect only entries accepted by the session for this request.
    pub(super) fn continue_to_prompt(&mut self) -> bool {
        if matches!(self.session.history_state(), HistoryState::Loading(_)) {
            return false;
        }
        let Some((before, remaining)) = self.prompt_page.take() else {
            return false;
        };
        let entries = &self.session.transcript().entries;
        let added = entries.partition_point(|entry| entry.id < before);
        remaining > 0
            && self.seek.is_none()
            && added > 0
            && !entries[..added]
                .iter()
                .any(|entry| matches!(entry.kind, EntryKind::User { .. }))
            && self.load_prompt_page(remaining)
    }

    /// Requests the next older page of entries from the server, returning
    /// whether a request was sent.
    pub(super) fn load_earlier_history(&mut self, limit: u32) -> bool {
        if self.link.is_none() {
            return false;
        }
        let Some(message) = self.session.request_history(limit) else {
            return false;
        };
        let Some((_, link)) = &self.link else {
            self.session.cancel_history_request();
            return false;
        };
        if link.send(message).is_err() {
            self.session.cancel_history_request();
            return false;
        }
        self.prompt_page = None;
        self.list_history = self.session.history_state();
        if !self.list_keys.is_empty() {
            super::super::glide::splice_in_place(&self.list, 0..1, 1);
        }
        true
    }

    /// Asks for the prompts before the first entry held, once, for the
    /// timeline to show them all.
    pub(super) fn load_outline(&mut self) {
        let Some((_, link)) = &self.link else {
            return;
        };
        if let Some(message) = self.session.request_outline()
            && link.send(message).is_err()
        {
            self.session.cancel_outline_request();
        }
        // The outline's answer names the first prompt; the next poll asks
        // for the rest of it.
        if let Some(message) = self.session.request_first_prompt()
            && link.send(message).is_err()
        {
            self.session.cancel_outline_request();
        }
    }

    /// Whether this connection's transcript is current, asking the program
    /// to say so when it may still be sending what was missed.
    pub(in crate::chat) fn caught_up(&mut self) -> bool {
        let Some((_, link)) = &self.link else {
            return false;
        };
        if !self.session.live() {
            return false;
        }
        if let Some(message) = self.session.catch_up.ask()
            && link.send(message).is_err()
        {
            self.session.catch_up = Default::default();
        }
        self.session.catch_up.current()
    }

    /// The prompt not loaded yet that the view is paging back to.
    pub(crate) fn seeking(&self) -> Option<EntryId> {
        self.seek
    }

    /// Gives up paging back: the user chose another place to read.
    pub(in crate::chat) fn cancel_seek(&mut self) {
        self.seek = None;
    }

    /// Unfolds the brought conversation when it hides the row at `index`.
    pub(crate) fn reveal(&mut self, index: usize) {
        if let Some(fold) = self.earlier().filter(|fold| fold.hides(index)) {
            self.toggle_earlier(fold);
        }
    }

    /// Goes to `prompt`, which the outline names and no page brought yet:
    /// to the top now, under the header saying how much is left, and to the
    /// prompt once it is loaded. Scrolling away gives it up.
    pub(crate) fn seek(&mut self, prompt: EntryId) -> bool {
        if !self.session.outline().contains(prompt) || self.list_keys.is_empty() {
            return false;
        }
        self.seek = Some(prompt);
        self.continue_seek();
        true
    }

    /// [`Self::seek`] for an entry of any kind, which the outline may not
    /// name. False when it is not before those held, or none can be loaded.
    pub(crate) fn seek_older(&mut self, entry: EntryId) -> bool {
        let older = self.list_keys.first().is_some_and(|(id, _)| entry < *id);
        let loadable = matches!(
            self.session.history_state(),
            HistoryState::Available | HistoryState::Loading(_)
        );
        if !older || !loadable {
            return false;
        }
        self.seek = Some(entry);
        self.continue_seek();
        true
    }

    /// Gives the search up once the user scrolled away from the top, where
    /// [`Self::continue_seek`] keeps the list. Runs before new rows move it.
    pub(super) fn check_seek(&mut self) {
        // A list with too few rows to scroll yet counts as at its end.
        if self.seek.is_some()
            && self.list.logical_scroll_top().item_ix > 0
            && self.list.max_offset_for_scrollbar().y > px(0.)
        {
            self.seek = None;
        }
    }

    /// Takes the next step to the prompt sought, with the list up to date.
    pub(super) fn continue_seek(&mut self) {
        let Some(prompt) = self.seek else {
            return;
        };
        let row = self.list_keys.partition_point(|(id, _)| *id < prompt);
        let arrived = row > 0 || self.list_keys.first().is_some_and(|(id, _)| *id == prompt);
        let ended = matches!(
            self.session.history_state(),
            HistoryState::Complete | HistoryState::Trimmed
        );
        let row = if arrived { row } else { 0 };
        // Each page may bring a fold over what it loaded, closed.
        self.reveal(row);
        let row = self.standing_row(row);
        if arrived || ended {
            self.seek = None;
        } else {
            self.load_earlier_history(SEEK_PAGE_LIMIT);
        }
        self.list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        });
        self.glide.user_scrolled();
    }

    /// Whether scrolling near the top should automatically page in older entries.
    pub(super) fn should_auto_load_history(&self) -> bool {
        self.session.live()
            && self.session.history_state() == HistoryState::Available
            && self.seek.is_none()
            && self.glide.stopped()
            && !self.list_keys.is_empty()
            && self.list.logical_scroll_top().item_ix <= AUTO_LOAD_TOP_ROWS
            && self.earlier().is_none_or(|fold| fold.open)
    }
}
