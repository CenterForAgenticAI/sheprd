//! Requesting older pages of a chat's kept on-disk thread from `sheprd-acp`.

use super::{super::session::HistoryState, ChatPane};

/// Entries requested per backward page so each prepend stays fast to lay out.
pub(crate) const HISTORY_PAGE_LIMIT: u32 = 100;

/// Scroll proximity to the top row that triggers proactive prefetching once the
/// user has scrolled away from the live tail, keeping scrolling stall-free.
const AUTO_LOAD_TOP_ROWS: usize = 24;

impl ChatPane {
    /// Requests the next older page of entries from the server, returning
    /// whether a request was sent.
    pub(crate) fn load_earlier_history(&mut self) -> bool {
        if self.link.is_none() {
            return false;
        }
        let Some(message) = self.session.request_history(HISTORY_PAGE_LIMIT) else {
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
        self.list_history = self.session.history_state();
        if !self.list_keys.is_empty() {
            super::super::glide::splice_in_place(&self.list, 0..1, 1);
        }
        true
    }

    /// Whether scrolling near the top should automatically page in older entries.
    pub(super) fn should_auto_load_history(&self) -> bool {
        self.session.live()
            && self.session.history_state() == HistoryState::Available
            && self.glide.stopped()
            && !self.list_keys.is_empty()
            && self.list.logical_scroll_top().item_ix <= AUTO_LOAD_TOP_ROWS
            && self.earlier().is_none_or(|fold| fold.open)
    }
}
