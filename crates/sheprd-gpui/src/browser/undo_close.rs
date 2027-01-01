//! Undo for closing a Herdr terminal tab, with `[undo_close_tab]` on.
//!
//! Herdr ends a tab's programs as it closes it, so a tab can only come back
//! as it was if it never closed. A close therefore waits: the window moves
//! on to a neighbour and hides the tab, as tearing one off does (see
//! [`super::hidden`]), and Herdr is asked to close it only once the undo
//! window passes. Reopen Closed Tab within it lists the tab again, its
//! programs and scrollback as they were. After it, the tab is recorded like
//! any other close, so Reopen Closed Tab opens a new shell or chat.
//!
//! Only this window hides the tab: Herdr's other clients list it until it
//! closes. One focused again in this window, as by Next Tab, is listed
//! again rather than closed under the user. A Herdr 1 workspace's last tab
//! closes at once, as does a Herdr 1 tab alone in its group. Herdr 2 can
//! show an empty space, so even its last chat can wait. As the app
//! quits or the window closes, waiting closes are queued at once, but only
//! queued: the connection drops queued work as it stops, so a close behind
//! another request, or on a connection already gone, leaves its tab open.
mod core;

use super::{Pick, Scope, Store, view::scope};
use crate::{SheprdWindow, browser::ClosedHerdrTab};
use crate::{
    i18n::fl,
    window::{Flash, FlashAction},
};
use gpui::{App, Context, Task, Window};
use serde_json::json;
use sheprd_chat_protocol::EndpointId;
use sheprd_client::Method;
use std::time::{Duration, Instant};

/// How soon a close that could not be queued is tried again, when no tick
/// comes first.
const RETRY: Duration = Duration::from_millis(100);

/// A tab whose close waits for the undo window to pass.
#[derive(Debug)]
struct Pending {
    scope: Scope,
    target: Target,
    due: Instant,
}

#[derive(Debug)]
enum Target {
    Herdr {
        boot: String,
        closed: ClosedHerdrTab,
    },
    Core(core::CoreTab),
}

impl Pending {
    fn chat_endpoint(&self) -> Option<&EndpointId> {
        match &self.target {
            Target::Herdr { closed, .. } => Some(closed.chat.as_ref()?.endpoint()),
            Target::Core(tab) => Some(&tab.endpoint),
        }
    }

    fn pick(&self) -> Pick {
        match &self.target {
            Target::Herdr { closed, .. } => Pick::Herdr(closed.tab_id.clone()),
            Target::Core(tab) => Pick::Page(tab.id),
        }
    }

    fn key(&self) -> (Scope, String) {
        let workspace = match &self.target {
            Target::Herdr { closed, .. } => &closed.workspace_id,
            Target::Core(tab) => &tab.workspace,
        };
        (self.scope.clone(), workspace.clone())
    }
}

/// The window's waiting closes, oldest first, and the wake for the next,
/// with the time it is for.
#[derive(Default)]
pub(crate) struct UndoClose {
    pending: Vec<Pending>,
    wake: Option<(Instant, Task<()>)>,
}

impl UndoClose {
    /// Whether the close of Herdr tab `tab` on the host `scope` is waiting,
    /// so it counts as closed. Hosts number their tabs alike.
    pub(crate) fn waits(&self, scope: &Scope, tab: &str) -> bool {
        self.pending.iter().any(|pending| {
            pending.scope == *scope
                && matches!(&pending.target, Target::Herdr { closed, .. } if closed.tab_id == tab)
        })
    }
}

/// What became of a waiting close on a poll.
enum Outcome {
    Wait,
    /// Herdr was asked to close it, or it is already gone.
    Done,
    /// Listed again: focused anew, its close could not be sent, or the
    /// daemon restarted under it.
    Restore,
}

impl SheprdWindow {
    pub(crate) fn offer_chat_undo(
        &mut self,
        key: (Scope, String),
        endpoint: &EndpointId,
        cx: &mut Context<Self>,
    ) {
        let mut flash = Flash::success(fl!("chat-resume-closed"));
        flash.action = Some(FlashAction::UndoChat {
            key,
            endpoint: endpoint.clone(),
        });
        self.show_flash(flash, cx);
    }

    pub(super) fn retire_chat_undo(&mut self, endpoint: &EndpointId, cx: &mut Context<Self>) {
        if matches!(&self.flash, Some((Flash { action: Some(FlashAction::UndoChat { endpoint: offered, .. }), .. }, _)) if offered == endpoint)
        {
            self.dismiss_flash(cx);
        }
    }

    pub(crate) fn undo_live_chat(
        &mut self,
        endpoint: &EndpointId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.browser.undo.pending.iter().rposition(|pending| {
            Some(pending.key()) == self.browser_key() && pending.chat_endpoint() == Some(endpoint)
        }) else {
            return false;
        };
        self.undo_pending(index, window, cx)
    }

    /// Hides `closed` and closes it once the undo window passes, when
    /// `[undo_close_tab]` is on and the tab is not its workspace's last.
    /// Returns whether it did, so the caller sends no close of its own.
    pub(crate) fn defer_tab_close(
        &mut self,
        closed: &ClosedHerdrTab,
        cx: &mut Context<Self>,
    ) -> bool {
        let undo = self.config.undo_close_tab;
        let Some(snapshot) = self.live.snapshot.as_ref().filter(|_| undo.enabled) else {
            return false;
        };
        let host = scope(&self.endpoints[self.selected_endpoint]);
        let undo_close = &self.browser.undo;
        let others = snapshot.tabs.iter().any(|tab| {
            tab.workspace_id == closed.workspace_id
                && tab.tab_id != closed.tab_id
                && !undo_close.waits(&host, &tab.tab_id)
        });
        if !others {
            return false;
        }
        let pending = Pending {
            scope: host,
            target: Target::Herdr {
                boot: snapshot.boot_id.clone(),
                closed: closed.clone(),
            },
            due: Instant::now() + undo.window,
        };
        let pick = pending.pick();
        self.leave_tab(&pick, cx);
        // Alone in its group, the tab had no neighbour to show instead, and
        // hiding it would leave it on screen to close under the user.
        // From here no group shows it, so one that does later was moved to
        // it: by the user, or by another client's focus.
        if self.group_shows(&pick) {
            return false;
        }
        self.browser.hidden.hide(pending.key(), [pick]);
        self.browser
            .undo
            .pending
            .retain(|old| old.scope != pending.scope || old.pick() != pending.pick());
        self.browser.undo.pending.push(pending);
        self.wake_undo_close(cx);
        cx.notify();
        true
    }

    /// Lists again the newest tab of the focused workspace whose close is
    /// waiting, and shows it. Returns whether there was one.
    pub(crate) fn undo_tab_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.browser_key() else {
            return false;
        };
        let Some(index) = self
            .browser
            .undo
            .pending
            .iter()
            .rposition(|pending| pending.key() == key)
        else {
            return false;
        };
        self.undo_pending(index, window, cx)
    }

    fn undo_pending(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let pending = self.browser.undo.pending.remove(index);
        let key = pending.key();
        if let Some(endpoint) = pending.chat_endpoint() {
            self.retire_chat_undo(endpoint, cx);
        }
        if let Target::Core(tab) = &pending.target
            && !tab.belongs_to(&pending.scope, cx)
        {
            self.browser.hidden.show(&key, &pending.pick());
            self.wake_undo_close(cx);
            return false;
        }
        let pick = pending.pick();
        self.browser.hidden.show(&key, &pick);
        if let Some(group) = self.ensure_layout().map(|layout| layout.owner(&pick)) {
            self.move_tab_to_group(pick, group, window, cx);
        }
        self.wake_undo_close(cx);
        cx.notify();
        true
    }

    /// Sends the closes that are due and drops those settled, on every tick
    /// and when a wake fires.
    pub(crate) fn poll_undo_close(&mut self, cx: &mut Context<Self>) {
        if self.browser.undo.pending.is_empty() {
            return;
        }
        let now = Instant::now();
        let pending = std::mem::take(&mut self.browser.undo.pending);
        let mut kept = Vec::with_capacity(pending.len());
        for entry in pending {
            match self.settle_undo_close(&entry, now, cx) {
                Outcome::Wait => kept.push(entry),
                Outcome::Done => {}
                Outcome::Restore => {
                    if let Some(endpoint) = entry.chat_endpoint() {
                        self.retire_chat_undo(endpoint, cx);
                    }
                    self.browser.hidden.show(&entry.key(), &entry.pick());
                }
            }
        }
        self.browser.undo.pending = kept;
        self.wake_undo_close(cx);
    }

    /// Whether the close of `tab` on the shown host waits, for tests.
    #[cfg(test)]
    pub(crate) fn undo_waits(&self, tab: &str) -> bool {
        let host = scope(&self.endpoints[self.selected_endpoint]);
        self.browser.undo.waits(&host, tab)
    }

    /// Sends every waiting close now, as the app quits or the window goes:
    /// a tab the user closed must not outlive the window that hid it. Only
    /// queued: a close the connection drops as it stops leaves its tab open.
    pub(crate) fn flush_undo_close(&mut self, cx: &mut App) {
        self.browser.undo.wake = None;
        for entry in std::mem::take(&mut self.browser.undo.pending) {
            let Target::Herdr { boot, closed } = &entry.target else {
                self.settle_undo_close(&entry, entry.due, cx);
                continue;
            };
            let handle = self
                .endpoints
                .iter()
                .find(|endpoint| scope(endpoint) == entry.scope)
                .and_then(|endpoint| endpoint.connection.handle.as_ref());
            if let Some(handle) = handle {
                let params = json!({ "tab_id": closed.tab_id });
                let _ = handle.request(boot, Method::TabClose, params);
            }
        }
    }

    fn settle_undo_close(&mut self, entry: &Pending, now: Instant, cx: &mut App) -> Outcome {
        let (boot, closed) = match &entry.target {
            Target::Core(tab) => return self.settle_core_close(tab, entry, now, cx),
            Target::Herdr { boot, closed } => (boot, closed),
        };
        let Some(index) = self
            .endpoints
            .iter()
            .position(|endpoint| scope(endpoint) == entry.scope)
        else {
            // The host is gone from the window, and its tab with it.
            return Outcome::Done;
        };
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[index].live
        };
        let Some(snapshot) = live.snapshot.as_ref() else {
            return Outcome::Wait;
        };
        // The daemon restarted: the tab it hid ended with the old boot, and
        // one listed now under its id is another tab, which must show.
        if snapshot.boot_id != *boot {
            return Outcome::Restore;
        }
        let tab = closed.tab_id.as_str();
        let Some(open) = snapshot
            .tabs
            .iter()
            .find(|open| open.tab_id == tab && open.workspace_id == closed.workspace_id)
        else {
            return Outcome::Done;
        };
        if index == self.selected_endpoint
            && self.browser_key() == Some(entry.key())
            && self.group_shows(&entry.pick())
        {
            return Outcome::Restore;
        }
        if now < entry.due {
            return Outcome::Wait;
        }
        let Some(handle) = &self.endpoints[index].connection.handle else {
            return Outcome::Wait;
        };
        match handle.request(boot, Method::TabClose, json!({ "tab_id": tab })) {
            Ok(_) => {
                // A hidden chat can receive its first prompt or switch sessions
                // during the grace period. Look up the tab on its own host,
                // retaining the original capture if the chat has detached.
                let current = ClosedHerdrTab::from_tab(snapshot, open, |id| {
                    if index == self.selected_endpoint {
                        self.chats.launching_chat(id)
                    } else {
                        self.host_chat(index, id)
                    }
                });
                let closed = if current.chat.is_some() {
                    current
                } else {
                    closed.clone()
                };
                if let Some(chat) = &closed.chat {
                    chat.remember(cx);
                }
                Store::update(cx, |store| {
                    store.unmark_archiving_herdr_tab(
                        &entry.scope,
                        boot,
                        &closed.workspace_id,
                        &closed.tab_id,
                    );
                    store.record_closed_herdr_tab(entry.scope.clone(), closed);
                });
                Outcome::Done
            }
            // The queue is momentarily full: the next tick tries again.
            Err(sheprd_client::Error::Full) => Outcome::Wait,
            Err(error) => {
                tracing::warn!(%error, "Could not close a tab after its undo window");
                Outcome::Restore
            }
        }
    }

    /// Wakes the window when the next close is due, which no tick may come
    /// for while the window is idle.
    fn wake_undo_close(&mut self, cx: &mut Context<Self>) {
        let Some(due) = self
            .browser
            .undo
            .pending
            .iter()
            .map(|entry| entry.due)
            .min()
        else {
            self.browser.undo.wake = None;
            return;
        };
        let now = Instant::now();
        if self
            .browser
            .undo
            .wake
            .as_ref()
            .is_some_and(|(set, _)| *set == due && due > now)
        {
            return;
        }
        // Past due, a close is retrying; the wake comes back for it shortly.
        let wait = due.saturating_duration_since(now).max(RETRY);
        let wake = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| this.poll_undo_close(cx));
        });
        self.browser.undo.wake = Some((due, wake));
    }
}

#[cfg(test)]
mod tests;
