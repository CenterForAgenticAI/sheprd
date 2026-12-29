//! What a window says when a tab does not open because too many are.
// i18n: migrated

use super::{MAX_HOST_TABS, MAX_TABS, Scope, TabsFull, scope, view::store};
use crate::{SheprdWindow, i18n::fl, window::Flash};
use gpui::{App, Context};

impl SheprdWindow {
    /// Warns that a tab on `on`'s host did not open, with how many are open.
    pub(crate) fn flash_tabs_full(&mut self, on: &Scope, cx: &mut Context<Self>) {
        self.show_flash(Flash::warning(self.tabs_full_text(on, cx)), cx);
    }

    pub(crate) fn tabs_full_text(&self, on: &Scope, cx: &App) -> String {
        match store(cx).and_then(|store| store.tabs_full(on)) {
            Some(TabsFull::All { open }) => {
                fl!("browser-tabs-full-all", open = open, most = MAX_TABS)
            }
            Some(TabsFull::Host { open }) => {
                let host = (self.endpoints.iter())
                    .find(|endpoint| scope(endpoint) == *on)
                    .map_or(on.as_str(), |endpoint| endpoint.label.as_str());
                fl!(
                    "browser-tabs-full-host",
                    host = host,
                    open = open,
                    most = MAX_HOST_TABS
                )
            }
            // Refused for another reason, or room was made since.
            None => fl!("browser-tab-not-opened"),
        }
    }
}
