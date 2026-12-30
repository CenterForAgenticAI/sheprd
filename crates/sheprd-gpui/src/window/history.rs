//! Unified window-level Back/Forward navigation across Activity Bar screens,
//! Mod apps, Herdr 1 panes, herdr-core / tmux panes, client tabs (browser,
//! review, code, editor, files, devices, machines), split groups, workspaces,
//! and hosts.

pub(crate) mod describe;
pub(crate) mod menu;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod trail;

pub(crate) use describe::StopSummary;
pub(crate) use menu::HistoryMenu;
pub(crate) use trail::{PendingReveal, Stop, Trail};

use crate::{
    NavigationTarget, SheprdWindow,
    browser::{Location, Pick, Shown, Store, TabId},
    endpoint::Step,
    sidebar::ActivityPanel,
    state::LiveState,
};
use gpui::{App, Context, Window};

impl SheprdWindow {
    /// Returns the live state for `endpoint_id`, reading `self.live` for the
    /// selected endpoint so tests and frames never see stale copies.
    pub(crate) fn endpoint_live(&self, endpoint_id: &str) -> Option<&LiveState> {
        let index = self.endpoints.iter().position(|e| e.id == endpoint_id)?;
        Some(if index == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[index].live
        })
    }

    /// Computes the window's current navigable stop from its live UI state.
    pub(crate) fn current_stop(&self, window: Option<&Window>, cx: &App) -> Option<Stop> {
        if let Some(app) = self.mod_app() {
            return Some(Stop::ModApp(app.to_owned()));
        }
        if let Some(panel) = self.activity_section() {
            return Some(Stop::Activity(panel));
        }
        let endpoint = self.endpoints.get(self.selected_endpoint)?.id.clone();

        // If a core terminal view literally holds keyboard focus in a drawn
        // group, prefer that exact split pane even before layout state catches up.
        if let Some(window) = window
            && let Some((tab, terminal)) = self.core_command_pane(window, cx)
            && self
                .group_slots()
                .iter()
                .any(|slot| self.group_shown(slot.id, cx) == Shown::Page(tab))
            && let Some(stored) = cx.try_global::<Store>().and_then(|store| store.get(tab))
        {
            return Some(Stop::CorePane {
                endpoint,
                workspace: stored.workspace_id.clone(),
                tab,
                terminal,
            });
        }

        // Check the active split group's shown content.
        if let Some(group) = self.active_group() {
            match self.group_shown(group, cx) {
                Shown::Page(tab_id) => {
                    let tab = cx
                        .try_global::<Store>()
                        .and_then(|store| store.get(tab_id))?;
                    if let Some(Location::CoreTerminal { active, panes, .. }) = &tab.location {
                        let terminal = self
                            .core_tab_active_terminal(tab_id)
                            .or_else(|| active.clone())
                            .or_else(|| panes.terminals().into_iter().next().cloned());
                        if let Some(terminal) = terminal {
                            return Some(Stop::CorePane {
                                endpoint,
                                workspace: tab.workspace_id.clone(),
                                tab: tab_id,
                                terminal,
                            });
                        }
                    }
                    return Some(Stop::PageTab {
                        endpoint,
                        workspace: tab.workspace_id.clone(),
                        tab: tab_id,
                    });
                }
                Shown::Empty => {
                    return self.kept_in_front().map(|workspace| Stop::KeptWorkspace {
                        endpoint,
                        workspace: workspace.to_owned(),
                    });
                }
                Shown::Elsewhere(_) => return None,
                Shown::Terminal => {}
            }
        }

        // A kept Herdr 2 / tmux workspace in front without an open tab.
        if let Some(workspace) = self.kept_in_front() {
            if workspace == crate::core_terminals::WORKSPACE
                && let Some(view) = self.core_fallback_view()
            {
                return Some(Stop::CoreShell {
                    endpoint,
                    terminal: view.read(cx).terminal().clone(),
                });
            }
            return Some(Stop::KeptWorkspace {
                endpoint,
                workspace: workspace.to_owned(),
            });
        }

        // Fallback shell when Herdr 1 is not installed.
        if self.live.missing_installation
            && let Some(view) = self.core_fallback_view()
        {
            return Some(Stop::CoreShell {
                endpoint,
                terminal: view.read(cx).terminal().clone(),
            });
        }

        // Otherwise: Herdr 1 focused pane, or the empty Workspaces screen
        // while no pane/tab is loaded yet.
        if let Some(snapshot) = self.live.snapshot.as_deref()
            && let Some(pane) = snapshot.focused_pane_id.as_ref()
        {
            return Some(Stop::HerdrPane {
                endpoint,
                boot: snapshot.boot_id.clone(),
                pane: pane.clone(),
            });
        }
        Some(Stop::Workspaces)
    }

    /// Whether `stop` still exists and can be navigated to right now.
    pub(crate) fn stop_reachable(&self, stop: &Stop, cx: &App) -> bool {
        match stop {
            Stop::Activity(panel) => {
                self.activity_bar_leads()
                    && *panel != ActivityPanel::Workspaces
                    && self.activity_panel_listed(*panel)
            }
            Stop::ModApp(name) => {
                self.activity_bar_leads()
                    && self
                        .mods
                        .get(name)
                        .is_some_and(|entry| entry.activity().is_some())
            }
            Stop::HerdrPane {
                endpoint,
                boot,
                pane,
            } => {
                let Some(index) = self.endpoints.iter().position(|e| e.id == *endpoint) else {
                    return false;
                };
                if !self.can_switch_endpoint(index) {
                    return false;
                }
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &self.endpoints[index].live
                };
                if index != self.selected_endpoint
                    && (!live.status.is_connected()
                        || self.endpoints[index]
                            .connection
                            .handle
                            .as_ref()
                            .is_none_or(|handle| handle.is_disconnected()))
                {
                    return false;
                }
                live.snapshot.as_deref().is_some_and(|snapshot| {
                    snapshot.boot_id == *boot && snapshot.panes.iter().any(|p| p.pane_id == *pane)
                })
            }
            Stop::CorePane {
                endpoint,
                workspace,
                tab,
                terminal,
            } => {
                let Some(stored) = cx.try_global::<Store>().and_then(|store| store.get(*tab))
                else {
                    return false;
                };
                if stored.workspace_id != *workspace {
                    return false;
                }
                let pane_exists = self
                    .core_tab_has_terminal(*tab, terminal)
                    .unwrap_or_else(|| match &stored.location {
                        Some(Location::CoreTerminal { panes, .. }) => panes.contains(terminal),
                        _ => false,
                    });
                pane_exists && self.workspace_reachable(endpoint, workspace)
            }
            Stop::CoreShell { endpoint, terminal } => {
                let Some(index) = self.endpoints.iter().position(|e| e.id == *endpoint) else {
                    return false;
                };
                self.can_switch_endpoint(index)
                    && self
                        .core_fallback_view()
                        .is_some_and(|view| view.read(cx).terminal() == terminal)
            }
            Stop::PageTab {
                endpoint,
                workspace,
                tab,
            } => {
                let Some(stored) = cx.try_global::<Store>().and_then(|store| store.get(*tab))
                else {
                    return false;
                };
                stored.workspace_id == *workspace && self.workspace_reachable(endpoint, workspace)
            }
            Stop::KeptWorkspace {
                endpoint,
                workspace,
            } => {
                let Some(index) = self.endpoints.iter().position(|e| e.id == *endpoint) else {
                    return false;
                };
                if !self.can_switch_endpoint(index) {
                    return false;
                }
                let scope = crate::browser::scope(&self.endpoints[index]);
                self.core_terminals
                    .session_of(&scope)
                    .is_some_and(|session| session.workspace(workspace).is_some())
            }
            Stop::Workspaces => self.activity_section().is_some() || self.mod_app().is_some(),
        }
    }

    fn workspace_reachable(&self, endpoint_id: &str, workspace_id: &str) -> bool {
        let Some(index) = self.endpoints.iter().position(|e| e.id == endpoint_id) else {
            return false;
        };
        if !self.can_switch_endpoint(index) {
            return false;
        }
        let scope = crate::browser::scope(&self.endpoints[index]);
        if self.browser_key().as_ref() == Some(&(scope.clone(), workspace_id.to_owned())) {
            return true;
        }
        if self
            .core_terminals
            .session_of(&scope)
            .is_some_and(|session| session.workspace(workspace_id).is_some())
        {
            return true;
        }
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[index].live
        };
        let endpoint = &self.endpoints[index];
        live.status.is_connected()
            && endpoint
                .connection
                .handle
                .as_ref()
                .is_some_and(|handle| !handle.is_disconnected())
            && live.snapshot.as_deref().is_some_and(|snapshot| {
                snapshot
                    .workspaces
                    .iter()
                    .any(|known| known.workspace_id == workspace_id)
            })
    }

    /// Whether a Herdr focus request or activation is actively in flight.
    fn focus_in_flight(&self) -> bool {
        self.pending_navigation.is_some()
            || self.pending_toast.is_some()
            || self.live.activation_pending()
    }

    /// Whether an in-flight travel should wait for the next focus change before
    /// clearing. Without surface support there is no navigation fence to watch,
    /// so a travel waits for the next focus change instead.
    fn travel_waiting(&self) -> bool {
        self.focus_in_flight() || (self.live.snapshot.is_some() && !self.live.supports_surface)
    }

    /// Observes the window's current stop and advances any pending async
    /// travel reveal once its Herdr workspace/pane settles.
    pub(crate) fn observe_nav_history(
        &mut self,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.nav_history.is_in_travel() {
            return;
        }
        self.finish_pending_reveal(window.as_deref_mut(), cx);
        if let Some(window) = window.as_deref_mut() {
            self.flush_core_focus(window, cx);
        }
        let in_flight = self.focus_in_flight();
        let waiting = self.travel_waiting();
        let stop = self.current_stop(window.as_deref(), cx);
        // While a non-travel Herdr navigation is actively in flight, wait until
        // it settles before recording a Herdr pane stop so intermediate states
        // (such as leaving an Activity screen before the target pane lands)
        // never pollute the trail.
        let suppress = self.nav_history.travel_index().is_none()
            && in_flight
            && matches!(stop, Some(Stop::HerdrPane { .. }));
        if !suppress {
            self.nav_history.observe(stop, waiting);
        }
    }

    fn finish_pending_reveal(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let Some(reveal) = self.nav_history.pending_reveal().cloned() else {
            return;
        };
        let Some(travel_index) = self.nav_history.travel_index() else {
            self.nav_history.clear_pending_reveal();
            return;
        };
        match reveal {
            PendingReveal::HerdrPane { endpoint, pane } => {
                if self
                    .endpoints
                    .get(self.selected_endpoint)
                    .is_none_or(|e| e.id != endpoint)
                {
                    return;
                }
                if self
                    .live
                    .snapshot
                    .as_deref()
                    .and_then(|s| s.focused_pane_id.as_deref())
                    != Some(pane.as_str())
                {
                    return;
                }
                // If a page tab was covering the Herdr tab in its group,
                // bring the Herdr tab back in front.
                if let Some(tab_id) = self
                    .live
                    .snapshot
                    .as_deref()
                    .and_then(|s| s.panes.iter().find(|p| p.pane_id == pane))
                    .map(|p| p.tab_id.clone())
                    && self
                        .layout()
                        .map(|layout| {
                            let owner = layout.owner(&Pick::Herdr(tab_id.clone()));
                            matches!(layout.pick(owner, None), Some(Pick::Page(_)))
                        })
                        .unwrap_or(false)
                {
                    self.reveal_herdr_pane(&pane);
                }
                self.nav_history.land(travel_index);
            }
            PendingReveal::CorePane {
                endpoint,
                workspace,
                tab,
                terminal,
            } => {
                let Some(index) = self.endpoints.iter().position(|e| e.id == endpoint) else {
                    self.nav_history.cancel_travel();
                    return;
                };
                let scope = crate::browser::scope(&self.endpoints[index]);
                if self.browser_key().as_ref() != Some(&(scope, workspace)) {
                    return;
                }
                if let Some(window) = window {
                    self.nav_history.set_in_travel(true);
                    self.show_core_pane(tab, &terminal, window, cx);
                    self.nav_history.land(travel_index);
                    self.nav_history.set_in_travel(false);
                } else {
                    // Queue deferred keyboard focus even when observed without
                    // a `Window` (such as from `poll_endpoints`) so the next
                    // frame or core poll gives the returned pane keyboard focus.
                    self.activate_core_pane_deferred(tab, terminal, true);
                    self.select_page_tab_in_layout(tab, cx);
                    self.nav_history.land(travel_index);
                }
                cx.notify();
            }
            PendingReveal::PageTab {
                endpoint,
                workspace,
                tab,
            } => {
                let Some(index) = self.endpoints.iter().position(|e| e.id == endpoint) else {
                    self.nav_history.cancel_travel();
                    return;
                };
                let scope = crate::browser::scope(&self.endpoints[index]);
                if self.browser_key().as_ref() != Some(&(scope, workspace)) {
                    return;
                }
                if let Some(window) = window {
                    self.nav_history.set_in_travel(true);
                    self.show_browser_tab_in(None, tab, window, cx);
                    self.nav_history.land(travel_index);
                    self.nav_history.set_in_travel(false);
                } else {
                    self.select_page_tab_in_layout(tab, cx);
                    self.nav_history.land(travel_index);
                }
                cx.notify();
            }
        }
    }

    fn select_page_tab_in_layout(&mut self, tab_id: TabId, cx: &App) {
        let Some(tab) = cx
            .try_global::<Store>()
            .and_then(|store| store.get(tab_id))
            .cloned()
        else {
            return;
        };
        let layout = self.layout_for((tab.scope, tab.workspace_id));
        let group = layout.owner(&Pick::Page(tab_id));
        layout.choose(group, Pick::Page(tab_id));
    }

    /// Whether `step` has a reachable stop to travel to.
    pub(crate) fn can_travel(&self, step: Step, cx: &App) -> bool {
        let current = self.current_stop(None, cx);
        self.nav_history
            .peek(step, current.as_ref(), |stop| self.stop_reachable(stop, cx))
            .is_some()
    }

    /// Summary of the next reachable stop in `step`'s direction, for tooltips.
    pub(crate) fn next_travel_summary(&self, step: Step, cx: &App) -> Option<StopSummary> {
        let current = self.current_stop(None, cx);
        let (_, stop) = self
            .nav_history
            .peek(step, current.as_ref(), |stop| self.stop_reachable(stop, cx))?;
        Some(self.describe_stop(stop, cx))
    }

    /// Back or Forward one reachable step along the window's unified trail.
    pub(crate) fn travel(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if self.nav_history.travel_index().is_none() {
            self.observe_nav_history(Some(window), cx);
        }
        let current = self.current_stop(Some(window), cx);
        let Some((index, _)) = self
            .nav_history
            .peek(step, current.as_ref(), |stop| self.stop_reachable(stop, cx))
        else {
            return;
        };
        self.travel_to(index, window, cx);
    }

    /// Travels directly to trail entry `index` (used by `travel` and the
    /// Back/Forward dropdown menu).
    pub(crate) fn travel_to(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stop) = self.nav_history.entry(index).cloned() else {
            return;
        };
        if !self.stop_reachable(&stop, cx) {
            return;
        }
        self.nav_history.set_in_travel(true);
        match stop {
            Stop::Activity(panel) => {
                self.show_activity_panel_without_recording(panel, window, cx);
                self.nav_history.land(index);
            }
            Stop::ModApp(name) => {
                self.select_mod_app_without_recording(&name, window, cx);
                self.nav_history.land(index);
            }
            Stop::HerdrPane { endpoint, pane, .. } => {
                self.travel_to_herdr_pane(index, &endpoint, &pane, window, cx);
            }
            Stop::CorePane {
                endpoint,
                workspace,
                tab,
                terminal,
            } => {
                self.travel_to_core_pane(index, &endpoint, &workspace, tab, &terminal, window, cx);
            }
            Stop::CoreShell { endpoint, .. } => {
                self.leave_activity_to_workspaces_without_recording(window, cx);
                if self.endpoints[self.selected_endpoint].id == endpoint
                    || self.select_endpoint(&endpoint, cx)
                {
                    if self.is_kept_workspace(crate::core_terminals::WORKSPACE) {
                        self.focus_kept_workspace(crate::core_terminals::WORKSPACE, cx);
                    }
                    self.ensure_layout();
                    if let Some(group) = self.primary_group().or_else(|| self.active_group()) {
                        if let Some(layout) = self.ensure_layout() {
                            layout.follow_terminal(group);
                        }
                        self.activate_group(group, window, cx);
                    }
                    if let Some(view) = self.core_fallback_view() {
                        window.focus(&view.read(cx).focus_handle().clone(), cx);
                    }
                    self.nav_history.land(index);
                }
            }
            Stop::PageTab {
                endpoint,
                workspace,
                tab,
            } => {
                self.travel_to_page_tab(index, &endpoint, &workspace, tab, window, cx);
            }
            Stop::KeptWorkspace {
                endpoint,
                workspace,
            } => {
                self.leave_activity_to_workspaces_without_recording(window, cx);
                if (self.endpoints[self.selected_endpoint].id == endpoint
                    || self.select_endpoint(&endpoint, cx))
                    && self.focus_kept_workspace(&workspace, cx)
                {
                    self.nav_history.land(index);
                }
            }
            Stop::Workspaces => {
                self.leave_activity_to_workspaces_without_recording(window, cx);
                window.focus(&self.focus, cx);
                self.nav_history.land(index);
            }
        }
        self.nav_history.set_in_travel(false);
    }

    fn travel_to_herdr_pane(
        &mut self,
        index: usize,
        endpoint: &str,
        pane: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same_endpoint = self.endpoints[self.selected_endpoint].id == endpoint;
        let already_focused = same_endpoint
            && self
                .live
                .snapshot
                .as_deref()
                .and_then(|s| s.focused_pane_id.as_deref())
                == Some(pane);
        if already_focused {
            self.leave_activity_to_workspaces_without_recording(window, cx);
            self.leave_kept_workspace();
            self.reveal_herdr_pane(pane);
            window.focus(&self.focus, cx);
            self.nav_history.land(index);
            cx.notify();
            return;
        }
        let queued = if same_endpoint {
            self.navigate(NavigationTarget::Pane(pane), cx)
        } else {
            self.navigate_endpoint(endpoint, NavigationTarget::Pane(pane), cx)
        };
        if queued {
            self.leave_activity_to_workspaces_without_recording(window, cx);
            window.focus(&self.focus, cx);
            let departed = self.current_stop(Some(window), cx);
            self.nav_history.begin(
                index,
                departed,
                Some(PendingReveal::HerdrPane {
                    endpoint: endpoint.to_owned(),
                    pane: pane.to_owned(),
                }),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn travel_to_core_pane(
        &mut self,
        index: usize,
        endpoint: &str,
        workspace: &str,
        tab: TabId,
        terminal: &sheprd_backend::TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ep_index) = self.endpoints.iter().position(|e| e.id == endpoint) else {
            return;
        };
        let scope = crate::browser::scope(&self.endpoints[ep_index]);
        let same_workspace =
            self.browser_key().as_ref() == Some(&(scope.clone(), workspace.into()));
        let kept = self
            .core_terminals
            .session_of(&scope)
            .is_some_and(|session| session.workspace(workspace).is_some());
        if same_workspace || kept {
            self.leave_activity_to_workspaces_without_recording(window, cx);
            if ep_index != self.selected_endpoint && !self.select_endpoint(endpoint, cx) {
                return;
            }
            if kept {
                self.focus_kept_workspace(workspace, cx);
            }
            self.show_core_pane(tab, terminal, window, cx);
            self.nav_history.land(index);
            return;
        }
        let queued = if ep_index == self.selected_endpoint {
            self.navigate(NavigationTarget::Workspace(workspace), cx)
        } else {
            self.navigate_endpoint(endpoint, NavigationTarget::Workspace(workspace), cx)
        };
        if queued {
            self.leave_activity_to_workspaces_without_recording(window, cx);
            window.focus(&self.focus, cx);
            let departed = self.current_stop(Some(window), cx);
            self.nav_history.begin(
                index,
                departed,
                Some(PendingReveal::CorePane {
                    endpoint: endpoint.to_owned(),
                    workspace: workspace.to_owned(),
                    tab,
                    terminal: terminal.clone(),
                }),
            );
        }
    }

    fn travel_to_page_tab(
        &mut self,
        index: usize,
        endpoint: &str,
        workspace: &str,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ep_index) = self.endpoints.iter().position(|e| e.id == endpoint) else {
            return;
        };
        let scope = crate::browser::scope(&self.endpoints[ep_index]);
        let same_workspace =
            self.browser_key().as_ref() == Some(&(scope.clone(), workspace.into()));
        let kept = self
            .core_terminals
            .session_of(&scope)
            .is_some_and(|session| session.workspace(workspace).is_some());
        if same_workspace || kept {
            self.leave_activity_to_workspaces_without_recording(window, cx);
            if ep_index != self.selected_endpoint && !self.select_endpoint(endpoint, cx) {
                return;
            }
            if kept {
                self.focus_kept_workspace(workspace, cx);
            }
            self.show_browser_tab_in(None, tab, window, cx);
            self.nav_history.land(index);
            return;
        }
        let queued = if ep_index == self.selected_endpoint {
            self.navigate(NavigationTarget::Workspace(workspace), cx)
        } else {
            self.navigate_endpoint(endpoint, NavigationTarget::Workspace(workspace), cx)
        };
        if queued {
            self.leave_activity_to_workspaces_without_recording(window, cx);
            window.focus(&self.focus, cx);
            let departed = self.current_stop(Some(window), cx);
            self.nav_history.begin(
                index,
                departed,
                Some(PendingReveal::PageTab {
                    endpoint: endpoint.to_owned(),
                    workspace: workspace.to_owned(),
                    tab,
                }),
            );
        }
    }

    /// Leaves any Activity Bar section or Mod app back to Workspaces without
    /// expanding a collapsed sidebar (unlike clicking the Workspaces icon).
    fn leave_activity_to_workspaces_without_recording(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let leaving_section = self.activity_section().is_some();
        let leaving_app = self.activity.app.take().is_some();
        if !leaving_section && !leaving_app {
            return;
        }
        self.activity.return_to = None;
        if self.activity.pick(ActivityPanel::Workspaces) {
            self.save_chrome();
        }
        self.sync_activity_section(cx);
        let _ = window;
        cx.notify();
    }
}
