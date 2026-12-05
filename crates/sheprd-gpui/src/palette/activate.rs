//! Running a chosen row: commands, Go To destinations, projects, and the
//! daemon custom commands a shortcut also reaches.

use super::{Action, Error, Frecency, Palette, Target, destination_exists, frecency};
use crate::{NavigationTarget, Result, SheprdWindow};
use gpui::*;
use sheprd_client::{Method, protocol::ClientShellCommandAction};

impl SheprdWindow {
    /// Opens a palette destination in a new side-by-side split group (`⇧↵`)
    /// where the current workspace supports splits (Herdr 2 core tabs/panes
    /// and same-workspace Herdr 1 tabs/panes); other actions activate normally.
    pub(super) fn activate_palette_split(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.palette.as_ref().is_none_or(Palette::busy) {
            return;
        }
        if !self.menu_target_current() {
            self.activate_palette(action, window, cx);
            return;
        }
        match &action {
            Action::Core { tab, terminal } => {
                let tab = *tab;
                let terminal = terminal.clone();
                self.remember_palette_action(&action, cx);
                self.dismiss_menu(window, cx);
                self.split_active_group(window, cx);
                let split_group = self.ensure_layout().map(|layout| layout.active());
                match terminal {
                    Some(terminal) => {
                        self.show_core_pane_in(split_group, tab, &terminal, window, cx)
                    }
                    None => self.show_browser_tab_in(split_group, tab, window, cx),
                }
                cx.notify();
            }
            Action::Go {
                endpoint,
                boot,
                target,
            } => {
                let same_workspace_tab = self
                    .live
                    .snapshot
                    .as_ref()
                    .filter(|_| self.endpoints[self.selected_endpoint].id == *endpoint)
                    .and_then(|snapshot| {
                        let focused = snapshot.focused_workspace_id.as_deref()?;
                        match target {
                            NavigationTarget::Tab(tab_id) => snapshot
                                .tabs
                                .iter()
                                .find(|tab| tab.tab_id == *tab_id && tab.workspace_id == focused)
                                .map(|tab| (tab.tab_id.clone(), None)),
                            NavigationTarget::Pane(pane_id) => snapshot
                                .panes
                                .iter()
                                .find(|pane| {
                                    pane.pane_id == *pane_id && pane.workspace_id == focused
                                })
                                .map(|pane| (pane.tab_id.clone(), Some(pane.pane_id.clone()))),
                            NavigationTarget::Workspace(_) => None,
                        }
                    });
                let Some((tab_id, pane_id)) = same_workspace_tab else {
                    self.activate_palette(action, window, cx);
                    return;
                };
                match self.go_to_ready(endpoint, boot, target.as_deref()) {
                    Ok(true) => {
                        self.remember_palette_action(&action, cx);
                        self.dismiss_menu(window, cx);
                        self.split_active_group(window, cx);
                        if let Some(group) = self.ensure_layout().map(|layout| layout.active()) {
                            self.choose_herdr_tab(group, &tab_id, window, cx);
                        }
                        if let Some(pane_id) = pane_id {
                            self.navigate(NavigationTarget::Pane(&pane_id), cx);
                        }
                    }
                    Ok(false) => self.activate_palette(action, window, cx),
                    Err(error) => {
                        if let Some(palette) = &mut self.menu.palette {
                            palette.error = Some(error.to_string());
                        }
                        cx.notify();
                    }
                }
            }
            _ => self.activate_palette(action, window, cx),
        }
    }

    fn remember_palette_action(&mut self, action: &Action, cx: &mut Context<Self>) {
        let identity = action.identity();
        let remembered = self.menu.palette.as_ref().and_then(|palette| {
            palette
                .entries
                .iter()
                .find(|entry| entry.action.identity() == identity)
                .and_then(|entry| entry.frecency.clone())
        });
        if let Some(key) = remembered {
            Frecency::update(cx, |history| history.visit(key, frecency::now()));
        }
    }

    pub(super) fn activate_palette(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A click chooses a row without moving the selection there, so
        // select it now: Resume Palette reopens on the row actually chosen.
        if let Some(palette) = &mut self.menu.palette {
            let chosen = action.identity();
            if let Some(row) = palette
                .filtered
                .iter()
                .position(|hit| palette.entries[hit.index].action.identity() == chosen)
            {
                palette.selected = row;
            }
        }
        let action = match action {
            Action::Note {
                endpoint,
                boot,
                workspace,
            } => Action::Go {
                endpoint,
                boot,
                target: NavigationTarget::Workspace(workspace),
            },
            action => action,
        };
        if self.menu.palette.as_ref().is_none_or(Palette::busy) {
            return;
        }
        // Found by identity, so a note row counts as its workspace.
        let identity = action.identity();
        let remembered = self.menu.palette.as_ref().and_then(|palette| {
            palette
                .entries
                .iter()
                .find(|entry| entry.action.identity() == identity)
                .and_then(|entry| entry.frecency.clone())
        });
        let remember = |cx: &mut Context<Self>| {
            if let Some(key) = remembered {
                Frecency::update(cx, |history| history.visit(key, frecency::now()));
            }
        };
        if !self.menu_target_current() {
            if let Some(palette) = &mut self.menu.palette {
                palette.error = Some(crate::i18n::fl!("palette-go-to-connection-changed"));
            }
            cx.notify();
            return;
        }
        if let Action::Native(command) = action {
            let core_view = self
                .menu
                .palette
                .as_mut()
                .and_then(|palette| palette.core_view.take());
            self.dismiss_menu(window, cx);
            // The menu hands the keyboard to the window; a herdr-core pane
            // takes it back so the command is that pane's.
            if let Some(view) = core_view.filter(|view| self.core_terminals.shows(view)) {
                window.focus(&view.read(cx).focus_handle().clone(), cx);
            }
            self.command(command, window, cx);
            return;
        }
        if let Action::Core { tab, terminal } = &action {
            remember(cx);
            self.dismiss_menu(window, cx);
            match terminal {
                Some(terminal) => self.show_core_pane(*tab, terminal, window, cx),
                None => self.show_browser_tab(*tab, window, cx),
            }
            return;
        }
        if let Action::Mod { name, id } = action {
            self.dismiss_menu(window, cx);
            self.send_to_mod(
                &name,
                sheprd_mods::Data::String(format!("command:{id}")),
                cx,
            );
            return;
        }
        if let Action::Automation { machine, matched } = action {
            self.dismiss_menu(window, cx);
            self.run_matched_automation(&machine, &matched, cx);
            return;
        }
        if let Action::Project(project) = action {
            remember(cx);
            self.activate_project(project, window, cx);
            return;
        }
        if let Action::NewProject(project) = action {
            self.create_project(project, window, cx);
            return;
        }
        if let Action::Go {
            endpoint,
            boot,
            target,
        } = &action
        {
            match self.go_to_ready(endpoint, boot, target.as_deref()) {
                Ok(selected) => {
                    remember(cx);
                    self.dismiss_menu(window, cx);
                    if selected {
                        self.navigate(target.as_deref(), cx);
                    } else {
                        self.navigate_endpoint(endpoint, target.as_deref(), cx);
                    }
                }
                Err(error) => {
                    if let Some(palette) = &mut self.menu.palette {
                        palette.error = Some(error.to_string());
                    }
                    cx.notify();
                }
            }
            return;
        }
        let result = (|| {
            if !self.input_ready() {
                return Err(Error::ConnectionNotReady.into());
            }
            let snapshot = self
                .live
                .snapshot
                .as_ref()
                .ok_or(crate::Error::NoSnapshot)?;
            let target = self
                .menu
                .palette
                .as_ref()
                .and_then(|p| p.target.as_ref())
                .ok_or(Error::NoSession)?;
            match &action {
                Action::Configured(id, action) => {
                    let mut target = target.clone();
                    if let Some(selection) = &mut target.selection {
                        self.fence_plugin_selection(selection);
                    }
                    target.invocation(snapshot, id, *action)
                }
                Action::Native(_)
                | Action::Go { .. }
                | Action::Project(_)
                | Action::NewProject(_)
                | Action::Note { .. }
                | Action::Core { .. }
                | Action::Mod { .. }
                | Action::Automation { .. } => unreachable!(),
            }
        })();
        match result {
            Ok(params) => {
                self.request_focus_change(Method::CommandInvoke.as_str(), None, |handle, boot| {
                    handle.request(boot, Method::CommandInvoke, params)
                });
                self.dismiss_menu(window, cx);
            }
            Err(error) => {
                if let Some(palette) = &mut self.menu.palette {
                    palette.error = Some(error.to_string());
                }
                cx.notify();
            }
        }
    }

    /// Runs a daemon custom command on the focused workspace, tab, and pane,
    /// as choosing it in the palette does; a shortcut has no palette to
    /// report a refusal in, so it reads as a local error instead.
    pub(crate) fn invoke_custom_command(
        &mut self,
        id: &str,
        action: ClientShellCommandAction,
        cx: &mut Context<Self>,
    ) {
        if self.activation_deadline.is_some()
            || !self.endpoints[self.selected_endpoint].surface_requested()
        {
            return;
        }
        let result = (|| {
            if !self.input_ready() {
                return Err(Error::ConnectionNotReady.into());
            }
            let snapshot = self
                .live
                .snapshot
                .as_ref()
                .ok_or(crate::Error::NoSnapshot)?;
            Target::capture(snapshot, self.plugin_selection()).invocation(snapshot, id, action)
        })();
        match result {
            Ok(params) => {
                self.request_focus_change(Method::CommandInvoke.as_str(), None, |handle, boot| {
                    handle.request(boot, Method::CommandInvoke, params)
                });
                self.discard_composition(cx);
            }
            Err(error) => self.local_error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// Checks a Go To destination against its host's current snapshot, and
    /// reports whether that host is the selected one. Another host is selected
    /// by the navigation itself, which waits for its surface when needed.
    fn go_to_ready(
        &self,
        endpoint: &str,
        boot: &str,
        target: NavigationTarget<&str>,
    ) -> Result<bool> {
        let index = self
            .endpoints
            .iter()
            .position(|e| e.id == endpoint && e.enabled)
            .ok_or(Error::HostUnavailable)?;
        let selected = index == self.selected_endpoint;
        // A workspace the app keeps answers for itself.
        if let NavigationTarget::Workspace(id) = target
            && boot.is_empty()
        {
            let kept = self
                .sessions(index)
                .core
                .is_some_and(|core| core.workspace(id).is_some());
            return kept
                .then_some(selected)
                .ok_or(Error::WorkspaceRemoved.into());
        }
        let live = if selected {
            &self.live
        } else {
            &self.endpoints[index].live
        };
        let snapshot = live.snapshot.as_ref().ok_or(Error::HostUnavailable)?;
        destination_exists(snapshot, boot, target)?;
        if selected && !self.input_ready() {
            return Err(Error::ConnectionNotReady.into());
        }
        Ok(selected)
    }
}
