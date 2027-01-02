//! Herdr 2 panes as Go To reaches them: every pane of the focused
//! workspace's herdr-core tabs that types into its terminal, and showing an
//! agent's pane. The agents themselves are listed with Herdr 1's
//! (`sidebar::Listed`). Mirrors are left out: the terminal they watch is
//! listed where it types.

use super::recent::RecentCorePane;
use crate::{
    SheprdWindow,
    browser::{Location, Store, TabId},
};
use gpui::{prelude::*, *};
use sheprd_backend::TerminalId;

/// A tab in a Herdr 1 workspace can only take focus once that workspace arrives.
pub(super) struct PendingLink {
    epoch: u64,
    started: std::time::Instant,
    workspace: String,
    pane: RecentCorePane,
}

impl SheprdWindow {
    /// Every pane of the focused workspace's herdr-core tabs that type into
    /// their terminals, tab by tab, as Go To lists them.
    pub(crate) fn listed_core_panes(&self, cx: &App) -> Vec<(TabId, TerminalId)> {
        let (Some(store), Some((scope, workspace))) =
            (cx.try_global::<Store>(), self.browser_key())
        else {
            return Vec::new();
        };
        store
            .in_workspace(&scope, &workspace)
            .filter_map(|tab| match &tab.location {
                Some(Location::CoreTerminal {
                    panes,
                    observe: false,
                    ..
                }) => Some((tab.id, panes.terminals())),
                _ => None,
            })
            .flat_map(|(tab, terminals)| {
                terminals
                    .into_iter()
                    .map(move |terminal| (tab, terminal.clone()))
            })
            .collect()
    }

    /// Shows `workspace` of the device `endpoint`, unless it is in front
    /// already. False when the window cannot go there.
    pub(crate) fn bring_core_workspace_forward(
        &mut self,
        endpoint: &str,
        workspace: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let in_front = self.endpoints[self.selected_endpoint].id == endpoint
            && self
                .browser_key()
                .is_some_and(|(_, shown)| shown == workspace);
        in_front
            || self.navigate_endpoint(endpoint, crate::NavigationTarget::Workspace(workspace), cx)
    }

    /// Shows a Herdr 2 agent the overview lists: its workspace, then its tab
    /// with its terminal in use, or the shell shown in place of Herdr 1.
    /// `tab` and `terminal` are as a `Session` names them.
    pub(crate) fn show_core_agent(
        &mut self,
        endpoint: &str,
        workspace: &str,
        tab: &str,
        terminal: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bring_core_workspace_forward(endpoint, workspace, cx);
        // A T3 Code thread not opened yet runs in no tab: open it.
        if self.open_t3_thread(terminal, cx).is_some() {
            return;
        }
        let Ok(tab) = tab.parse::<u64>() else {
            return;
        };
        if tab == super::SHELL_TAB {
            if let Some(view) = self.core_fallback_view() {
                window.focus(&view.read(cx).focus_handle().clone(), cx);
            }
            return;
        }
        let Ok(terminal) = TerminalId::new(terminal) else {
            return;
        };
        let tab = TabId::from(tab);
        // A tab of a workspace not shown since launch has no state until a
        // sync restores it; without it the pane asked for would not be the
        // one put in use.
        if !self.core_terminals.tabs.contains_key(&tab) {
            self.sync_core_views(cx);
        }
        self.show_core_pane(tab, &terminal, window, cx);
    }

    /// Shows the tab of this computer's core holding `terminal`, in its
    /// workspace, as a `sheprd://chat/core:t7` link in a chat asks: the tab
    /// it types in rather than a mirror, or the shell shown in place of a
    /// missing Herdr 1. False when nothing local holds it.
    pub(crate) fn show_local_core_terminal(
        &mut self,
        terminal: &TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.core_host() else {
            return false;
        };
        self.show_core_terminal_on(index, terminal, window, cx)
    }

    /// [`Self::show_local_core_terminal`] for the endpoint at `index`.
    pub(crate) fn show_core_terminal_on(
        &mut self,
        index: usize,
        terminal: &TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let local = self.core_host() == Some(index);
        let scope = crate::browser::scope(&self.endpoints[index]);
        // Prefer the tab it types in to a mirror. Even two local daemon
        // sockets can have the same terminal address.
        let holder = |mirror: bool| {
            cx.try_global::<Store>().and_then(|store| {
                store.in_scope(&scope).find_map(|tab| match &tab.location {
                    Some(Location::CoreTerminal { panes, observe, .. })
                        if *observe == mirror && panes.contains(terminal) =>
                    {
                        Some((tab.id, tab.workspace_id.clone()))
                    }
                    _ => None,
                })
            })
        };
        let Some((tab, workspace)) = holder(false).or_else(|| holder(true)) else {
            // The shell shown in place of a missing Herdr 1 is in no tab.
            if !local || self.core_terminals.fallback_terminal() != Some(terminal) {
                return false;
            }
            // The view can still use the shell's name rather than its address.
            let Some(terminal) = self.core_fallback_terminal(cx) else {
                return false;
            };
            let shell = RecentCorePane::Shell { terminal };
            if self.navigate_recent_core(&shell, cx).is_none() {
                return false;
            }
            self.core_terminals.pending_link = None;
            return self.show_recent_core(&shell, window, cx);
        };
        // Saved tabs can outlive their workspace. Never leave the current
        // space or focus an invisible pane for one of those tabs.
        if self.sessions(index).workspace(&workspace).is_none() {
            return false;
        }
        let endpoint = self.endpoints[index].id.clone();
        if !self.navigate_endpoint(
            &endpoint,
            crate::NavigationTarget::Workspace(&workspace),
            cx,
        ) {
            return false;
        }
        self.core_terminals.pending_link = None;
        if self
            .browser_key()
            .is_none_or(|(host, front)| host != scope || front != workspace)
        {
            // navigate_endpoint may only have queued workspace.focus. Never
            // focus a cached view behind the current space, or lose the split
            // selection by trying to activate it before its tab is restored.
            self.core_terminals.pending_link = Some(PendingLink {
                epoch: self.selection_epoch,
                started: std::time::Instant::now(),
                workspace,
                pane: RecentCorePane::Tab {
                    tab,
                    terminal: terminal.clone(),
                },
            });
            self.core_terminals.focus_wanted = None;
            window.focus(&self.focus, cx);
            cx.notify();
            return true;
        }
        if !self.core_terminals.tabs.contains_key(&tab) {
            self.sync_core_views(cx);
        }
        self.show_core_pane(tab, terminal, window, cx);
        true
    }

    /// Called after the workspace's saved splits have been restored. A newer
    /// navigation, connection, or keyboard choice supersedes the link.
    pub(super) fn reveal_linked_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.core_terminals.pending_link.take() else {
            return;
        };
        if link.epoch != self.selection_epoch
            || !super::keyboard_free(window.focused(cx).as_ref(), &self.focus)
            || self.pending_toast.is_some()
            || self.menu.page.is_some()
            || self.menu.application.is_some()
        {
            return;
        }
        let activation = self.live.activation.as_ref();
        if activation.is_some_and(|a| a.failed) {
            return;
        }
        let pending = self
            .pending_navigation
            .as_ref()
            .or_else(|| activation?.focus.as_ref());
        if let Some(target) = pending {
            if target.as_deref() == crate::NavigationTarget::Workspace(link.workspace.as_str()) {
                self.core_terminals.pending_link = Some(link);
            }
            return;
        }
        if self
            .browser_key()
            .is_some_and(|(_, workspace)| workspace == link.workspace)
        {
            // Revalidate ownership: another window may have moved or closed the split.
            self.show_recent_core(&link.pane, window, cx);
        } else if !self.live.supports_surface
            && self.live.status.is_connected()
            && link.started.elapsed() < std::time::Duration::from_secs(5)
        {
            // Older daemons have no activation fence. Wait briefly for the
            // snapshot instead of dropping the link on the very next tick.
            self.core_terminals.pending_link = Some(link);
        }
    }

    /// Title reported by `tab`'s `terminal` view, if one is live.
    pub(crate) fn core_pane_title(
        &self,
        tab: TabId,
        terminal: &TerminalId,
        cx: &App,
    ) -> Option<String> {
        self.core_terminals
            .views
            .get(&(tab, terminal.clone()))
            .and_then(|view| view.read(cx).title().map(str::to_owned))
    }

    /// Active terminal ID for `tab`, if its panes are loaded.
    pub(crate) fn core_tab_active_terminal(&self, tab: TabId) -> Option<TerminalId> {
        self.core_terminals
            .tabs
            .get(&tab)
            .map(|shown| shown.active.clone())
    }

    /// Whether `tab`'s loaded panes contain `terminal` (`None` if unloaded).
    pub(crate) fn core_tab_has_terminal(&self, tab: TabId, terminal: &TerminalId) -> Option<bool> {
        self.core_terminals
            .tabs
            .get(&tab)
            .map(|shown| shown.panes.contains(terminal))
    }

    /// Activates `terminal` in `tab` without needing a `Window` yet, optionally
    /// flagging `tab` for focus on the next frame.
    pub(crate) fn activate_core_pane_deferred(
        &mut self,
        tab: TabId,
        terminal: TerminalId,
        focus: bool,
    ) {
        if let Some(shown) = self.core_terminals.tabs.get_mut(&tab) {
            if shown.zoom.is_open() && shown.zoomed.as_ref() != Some(&terminal) {
                shown.set_zoom(None);
            }
            shown.activate(terminal);
        }
        if focus {
            self.core_terminals.focus_wanted = Some(tab);
        }
    }

    /// Shows `tab` with `terminal` as its pane in use, unzoomed if another
    /// pane filled it, and gives that pane the keyboard.
    pub(crate) fn show_core_pane(
        &mut self,
        tab: TabId,
        terminal: &TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_core_pane_in(None, tab, terminal, window, cx);
    }

    /// Shows `tab` with `terminal` active in `group` (or its existing group).
    pub(crate) fn show_core_pane_in(
        &mut self,
        group: Option<crate::browser::GroupId>,
        tab: TabId,
        terminal: &TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.observe_nav_history(Some(window), cx);
        if let Some(shown) = self.core_terminals.tabs.get_mut(&tab) {
            if shown.zoom.is_open() && shown.zoomed.as_ref() != Some(terminal) {
                shown.set_zoom(None);
            }
            shown.activate(terminal.clone());
        }
        self.show_browser_tab_in(group, tab, window, cx);
        self.observe_nav_history(Some(window), cx);
        cx.notify();
    }

    /// Opens the pane menu of a Herdr 2 agent the sidebar lists, its
    /// workspace and host first brought forward as a click brings them, so
    /// the menu acts where the agent is and its tab state is restored.
    pub(crate) fn open_core_agent_menu(
        &mut self,
        endpoint: &str,
        target: &crate::sidebar::AgentTarget,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let crate::sidebar::AgentTarget::Core {
            workspace,
            tab,
            terminal,
        } = target
        else {
            return;
        };
        let (Ok(number), Ok(terminal_id)) =
            (tab.parse::<u64>(), TerminalId::new(terminal.as_str()))
        else {
            return;
        };
        // The menu's actions, Move To's destinations among them, are those
        // of the workspace and host in front: bring the agent's forward.
        self.show_core_agent(endpoint, workspace, tab, terminal, window, cx);
        let tab_id = TabId::from(number);
        self.open_core_menu(
            super::menu::Target::Pane {
                tab: tab_id,
                terminal: terminal_id,
            },
            position,
            window,
            cx,
        );
    }
}
