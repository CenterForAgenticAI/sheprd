//! Hosts without herdr-core: finding them early, and saying so.

use super::*;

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
