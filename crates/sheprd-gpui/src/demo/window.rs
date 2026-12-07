//! The demo's first window: once this computer's made-up core has filled
//! the store, it opens on the first project's first tab rather than on an
//! empty body.

use crate::{SheprdWindow, browser::Store};
use gpui::{Context, Window};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set once a window has opened the demo's first tab; later windows and
/// later ticks leave the person's choice alone.
static OPENED: AtomicBool = AtomicBool::new(false);

impl SheprdWindow {
    /// In the demo, shows the first tab of this computer's first workspace
    /// once it is known. Runs each tick; does nothing after the first time.
    pub(crate) fn open_demo_once(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !super::active() || OPENED.load(Ordering::Acquire) {
            return;
        }
        let Some(local) = self.endpoints.first() else {
            return;
        };
        let scope = crate::browser::scope(local);
        let Some((tab, workspace)) = cx.try_global::<Store>().and_then(|store| {
            store
                .in_scope(&scope)
                .next()
                .map(|tab| (tab.id, tab.workspace_id.clone()))
        }) else {
            return;
        };
        OPENED.store(true, Ordering::Release);
        self.go_to_workspace(0, &workspace, cx);
        self.show_browser_tab(tab, window, cx);
    }
}
