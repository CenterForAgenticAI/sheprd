//! Hosts without herdr-core: finding them early, and saying so.

use super::*;
use crate::{browser::Store, core_terminals::Wanted};

/// What to say of a host without herdr-core. Only another host's menu can
/// install one; on this computer the error says how to.
pub(super) fn core_missing_flash(local: bool, error: &Error, workspace: bool) -> Flash {
    if local {
        let reason = error.to_string();
        Flash::warning(fl!("core-terminals-unavailable", reason = reason))
    } else if workspace {
        Flash::warning(fl!("core-terminals-workspaces-need-core"))
    } else {
        Flash::hint(fl!("core-terminals-host-without-core"))
    }
}

impl SheprdWindow {
    /// Tells the user why the terminal `wanted` did not start. A new tab or
    /// space on a host without herdr-core is made by the host's Herdr
    /// instead, as it was before Herdr 2.
    pub(in crate::core_terminals) fn core_unavailable(
        &mut self,
        wanted: Wanted,
        error: &Error,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = wanted.file.is_none() && wanted.spawn.argv.is_empty();
        let cwd = wanted.spawn.cwd;
        let purpose = wanted.purpose;
        // A workspace the app keeps has no Herdr to make the tab instead:
        // one left empty goes, a new one for a shell is made in the host's
        // Herdr, and so is every later one, as the host lacks a core.
        if error.core_missing()
            && let Purpose::Tab {
                scope, workspace, ..
            } = &purpose
            && crate::browser::is_kept_id(workspace)
        {
            let local = scope.is_local();
            // Not the stand-in workspace, which nobody asked for and which has
            // the same ID on every host.
            let asked_here = workspace != crate::core_terminals::WORKSPACE
                && *scope == crate::browser::scope(&self.endpoints[self.selected_endpoint])
                && self.kept_in_front() == Some(workspace.as_str());
            let new = (shell && asked_here)
                .then(|| cx.try_global::<Store>()?.kept_workspace(scope, workspace))
                .flatten()
                .map(|kept| kept.named.custom().then(|| kept.label.clone()));
            // With no Herdr 1 either, the workspace stays to say what failed.
            if !local || !self.live.missing_installation {
                self.forget_empty_kept_workspace(scope, workspace, window, cx);
            }
            let left = cx
                .try_global::<Store>()
                .is_none_or(|store| store.kept_workspace(scope, workspace).is_none());
            let moved =
                left && new.is_some_and(|label| self.open_space_in_herdr_1(label, cwd, window, cx));
            let flash = if moved && !local {
                Flash::hint(fl!("core-terminals-space-without-core"))
            } else {
                core_missing_flash(local, error, true)
            };
            self.show_flash(flash, cx);
            return;
        }
        // A saved host's stand-in workspace whose first shell did not start
        // goes while empty, so it is kept and its shell tried again once the
        // core may be dialled again.
        if let Purpose::Tab {
            scope, workspace, ..
        } = &purpose
            && !scope.is_local()
            && workspace == crate::core_terminals::WORKSPACE
        {
            self.forget_empty_kept_workspace(scope, workspace, window, cx);
        }
        // Only while the workspace the tab was asked for is still the one
        // shown, since the Herdr tab opens in the focused workspace.
        if error.core_missing()
            && let Purpose::Tab {
                scope,
                workspace,
                focus: true,
                ..
            } = &purpose
            && self
                .browser_key()
                .is_some_and(|(focused, shown)| focused == *scope && shown == *workspace)
        {
            let flash = core_missing_flash(scope.is_local(), error, false);
            self.command(Command::Tab, window, cx);
            self.show_flash(flash, cx);
            return;
        }
        let reason = error.to_string();
        self.show_flash(
            Flash::warning(fl!("core-terminals-unavailable", reason = reason)),
            cx,
        );
    }

    /// Makes a space in the shown host's Herdr 1, in place of one its missing
    /// herdr-core could not run. False when that Herdr takes no request now.
    fn open_space_in_herdr_1(
        &mut self,
        label: Option<String>,
        cwd: Option<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let index = self.selected_endpoint;
        if !self.space_backend_availability(index, cx).herdr
            || self.activation_deadline.is_some()
            || !self.endpoints[index].surface_requested()
        {
            return false;
        }
        let mut params = serde_json::json!({"focus": true, "trust_repository": false});
        if let Some(label) = label {
            params["label"] = label.into();
        }
        if let Some(cwd) = cwd {
            params["cwd"] = serde_json::json!(cwd);
        }
        let method = sheprd_client::Method::WorkspaceCreate;
        let asked = self.request_focus_change(method.as_str(), None, |handle, boot| {
            handle.request(boot, method, params)
        });
        if asked {
            self.discard_composition(cx);
            self.leave_kept_workspace();
            window.focus(&self.focus, cx);
        }
        asked
    }

    /// Whether an automatic choice of Herdr 2 for the saved host at `index`
    /// must wait: its herdr-core is still being looked for, and its Herdr 1
    /// takes the work when there is none. Starts looking when nothing has.
    /// This computer needs no wait: the app brings its own herdr-core.
    pub(crate) fn awaits_core_check(&mut self, index: usize, cx: &gpui::App) -> bool {
        if !self.endpoints[index].connection.target.is_remote()
            || !self.space_backend_availability(index, cx).herdr
        {
            return false;
        }
        let host = Host::of(&crate::browser::scope(&self.endpoints[index]));
        let Some(hub) = self.core_hub(&host) else {
            return false;
        };
        if matches!(hub.state(), State::Idle) {
            hub.connect(crate::core_terminals::Start::Join);
        }
        matches!(hub.state(), State::Connecting(_))
    }

    /// Dials the shown host's herdr-core once while new terminals use Herdr
    /// 2, so a host without one is known before the user asks for a space
    /// there, and gets it in its Herdr 1 instead.
    pub(super) fn look_for_core_on_shown_host(&mut self) {
        let endpoint = &self.endpoints[self.selected_endpoint];
        if self.config.terminal_backend != crate::config::TerminalBackend::Core
            || !endpoint.enabled
            || !endpoint.connection.target.is_remote()
            || !self.live.status.is_connected()
        {
            return;
        }
        let host = Host::of(&crate::browser::scope(endpoint));
        if let Some(hub) = self.core_hub(&host)
            && matches!(hub.state(), State::Idle)
        {
            hub.connect(crate::core_terminals::Start::Join);
        }
    }
}
