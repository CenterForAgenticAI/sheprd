//! A Herdr 2 chat is a driven page. Keep it in the shared tab store while
//! hidden so its terminals, chat connections and drafts remain intact.
//! Program exits, moves, mirrors and automated cleanups never defer a kill.
use super::{Outcome, Pending, Target};
use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store, Tab, TabId},
    chat::{core_pane, resume::ClosedChat},
    core_terminals::Host,
};
use gpui::{App, Context, Window};
use sheprd_backend::{TerminalBackend, TerminalId};
use sheprd_chat_protocol::EndpointId;
use std::time::Instant;

type Capture = (ClosedChat, Option<String>);

#[derive(Debug)]
pub(super) struct CoreTab {
    pub(super) id: TabId,
    pub(super) workspace: String,
    terminals: Vec<TerminalId>,
    selected: TerminalId,
    pub(super) endpoint: EndpointId,
    saved: Option<Capture>,
}

impl CoreTab {
    pub(super) fn belongs_to(&self, scope: &Scope, cx: &App) -> bool {
        let Some(tab) = cx
            .try_global::<Store>()
            .and_then(|store| store.get(self.id))
        else {
            return false;
        };
        &tab.scope == scope
            && tab.workspace_id == self.workspace
            && !tab.is_herdr_app()
            && matches!(&tab.location, Some(Location::CoreTerminal { panes, observe: false, .. })
                if panes.terminals().into_iter().eq(&self.terminals))
    }
}

impl SheprdWindow {
    /// User closes from the keyboard, tab strip, context menu or Close Others.
    pub(crate) fn close_user_page(
        &mut self,
        id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_browser_tab(id, true, window, cx);
    }

    pub(crate) fn close_browser_tab(
        &mut self,
        id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_browser_tab(id, false, window, cx);
    }

    // A single split pane is removed immediately. The phone may also
    // have ended a tab's terminals before requesting its layout change.
    // Keep the session for Reopen Closed Tab if still available.
    pub(crate) fn remember_core_chat(
        &mut self,
        id: TabId,
        pane: Option<&TerminalId>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = cx.try_global::<Store>().and_then(|store| store.get(id)) else {
            return;
        };
        let Some(saved) = self.capture_core_tab(tab, pane).and_then(|core| core.saved) else {
            return;
        };
        let key = (tab.scope.clone(), tab.workspace_id.clone());
        if pane.is_some() {
            self.offer_chat_undo(key.clone(), saved.0.endpoint(), cx);
        }
        saved.0.remember(cx);
        Store::update(cx, |store| store.record_closed_core_chat(key, saved));
    }

    fn capture_core_tab(&self, tab: &Tab, only: Option<&TerminalId>) -> Option<CoreTab> {
        let Location::CoreTerminal {
            panes,
            observe: false,
            active,
            ..
        } = tab.location.as_ref()?
        else {
            return None;
        };
        if tab.is_herdr_app() {
            return None;
        }
        let host = Host::of(&tab.scope);
        let terminals = panes.terminals();
        let identify = |id: &TerminalId| {
            if TerminalBackend::owner(id) != TerminalBackend::Core {
                return None;
            }
            let info = self.core_terminals.info(tab.id, id)?;
            let endpoint = sheprd_core_client::convert::chat_endpoint(info)?;
            Some((id.clone(), endpoint))
        };
        // When closing a whole split tab, prefer the active chat. A
        // single pane close must never capture a sibling's conversation.
        let (selected, endpoint) = match only {
            Some(id) => identify(id),
            None => self
                .core_terminals
                .active_terminal(tab.id)
                .or(active.as_ref())
                .filter(|id| terminals.contains(id))
                .and_then(identify)
                .or_else(|| terminals.iter().copied().find_map(identify)),
        }?;
        let saved = self.capture_core_session(tab.id, &host, &selected, &endpoint);
        Some(CoreTab {
            id: tab.id,
            workspace: tab.workspace_id.clone(),
            selected,
            endpoint,
            terminals: terminals.into_iter().cloned().collect(),
            saved,
        })
    }

    fn capture_core_session(
        &self,
        tab: TabId,
        host: &Host,
        terminal: &TerminalId,
        endpoint: &EndpointId,
    ) -> Option<Capture> {
        let key = core_pane::key_on(host, terminal);
        let pane = self
            .chats
            .launching_chat_on(&key, self.core_chat_route(host).as_ref())?;
        let (chat, cwd) = ClosedChat::from_endpoint(pane, endpoint.clone())?;
        let cwd = cwd.or_else(|| {
            self.core_terminals
                .info(tab, terminal)?
                .cwd
                .as_ref()?
                .to_str()
                .map(str::to_owned)
        });
        Some((chat, cwd))
    }

    pub(in crate::browser) fn commit_or_defer_page(
        &mut self,
        tab: &Tab,
        user_close: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = user_close
            .then(|| self.capture_core_tab(tab, None))
            .flatten()
        else {
            Store::update(cx, |store| store.close(tab.id));
            return;
        };
        let undo = self.config.undo_close_tab;
        if undo.enabled || core.saved.is_some() {
            self.offer_chat_undo(
                (tab.scope.clone(), tab.workspace_id.clone()),
                &core.endpoint,
                cx,
            );
        }
        if !undo.enabled {
            self.finish_core_close(tab.id, core.saved, cx);
            return;
        }
        let pending = Pending {
            scope: tab.scope.clone(),
            due: Instant::now() + undo.window,
            target: Target::Core(core),
        };
        self.browser.hidden.hide(pending.key(), [pending.pick()]);
        self.browser
            .undo
            .pending
            .retain(|old| old.pick() != pending.pick());
        self.browser.undo.pending.push(pending);
        self.wake_undo_close(cx);
    }

    fn finish_core_close(&self, id: TabId, saved: Option<Capture>, cx: &mut App) {
        let Some(tab) = Store::update(cx, |store| store.close(id)) else {
            return;
        };
        // Reopen Closed Tab targets the selected pane. Recently Closed
        // also lists the other conversations ended by this tab close.
        if let Some(Location::CoreTerminal { panes, .. }) = &tab.location
            && panes.count() > 1
        {
            for terminal in panes.terminals() {
                let Some(info) = self.core_terminals.info(id, terminal) else {
                    continue;
                };
                let Some(endpoint) = sheprd_core_client::convert::chat_endpoint(info) else {
                    continue;
                };
                if saved
                    .as_ref()
                    .is_some_and(|(chat, _)| chat.endpoint() == &endpoint)
                {
                    continue;
                }
                if let Some((chat, _)) =
                    self.capture_core_session(id, &Host::of(&tab.scope), terminal, &endpoint)
                {
                    chat.remember(cx);
                }
            }
        }
        if let Some(chat) = saved {
            chat.0.remember(cx);
            Store::update(cx, |store| {
                store.record_closed_core_chat((tab.scope, tab.workspace_id), chat)
            });
        }
    }

    pub(super) fn settle_core_close(
        &mut self,
        tab: &CoreTab,
        entry: &Pending,
        now: Instant,
        cx: &mut App,
    ) -> Outcome {
        // Another window may have moved, split or replaced the tab while
        // this one hid it. Never close the new occupants.
        if !tab.belongs_to(&entry.scope, cx)
            || (self.browser_key() == Some(entry.key()) && self.group_shows(&entry.pick()))
        {
            return Outcome::Restore;
        }
        if now < entry.due {
            return Outcome::Wait;
        }
        if let Some((panes, observe)) = self.core_terminals.tab_layout(tab.id)
            && (observe || !panes.terminals().into_iter().eq(&tab.terminals))
        {
            return Outcome::Restore;
        }
        if let Some(info) = self.core_terminals.info(tab.id, &tab.selected)
            && sheprd_core_client::convert::chat_endpoint(info).as_ref() != Some(&tab.endpoint)
        {
            return Outcome::Restore;
        }
        let latest = self.capture_core_session(
            tab.id,
            &Host::of(&entry.scope),
            &tab.selected,
            &tab.endpoint,
        );
        self.finish_core_close(tab.id, latest.or_else(|| tab.saved.clone()), cx);
        self.browser.hidden.show(&entry.key(), &entry.pick());
        Outcome::Done
    }
}
