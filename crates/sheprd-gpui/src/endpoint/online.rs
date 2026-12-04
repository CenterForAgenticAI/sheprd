//! Whether a host answers through any supported backend: Herdr 1,
//! herdr-core (Herdr 2), tmux, or an attached chat service such as T3 Code.

use crate::{
    SheprdWindow,
    chat::{Route, Surface},
    core_terminals::Host,
    endpoint::Endpoint,
    i18n::fl,
};
use sheprd_client::ConnectTarget;

impl SheprdWindow {
    /// Whether the host at `index` answers through any supported backend:
    /// Herdr 1, herdr-core, tmux, or an attached chat (such as T3 Code).
    pub(crate) fn endpoint_online(&self, index: usize) -> bool {
        let Some(endpoint) = self.endpoints.get(index) else {
            return false;
        };
        if !endpoint.enabled || endpoint.suspended() {
            return false;
        }
        let live = self.live_at(index);
        if live.status.is_connected() && endpoint.outage().is_none() {
            return true;
        }
        let Some(host) = backend_host(endpoint) else {
            return false;
        };
        if self.core_terminals.answers(&host) {
            return true;
        }
        self.chat_attached_on(index, endpoint, &host)
    }

    /// Whether `endpoint` is online, looked up by its endpoint ID.
    pub(crate) fn host_online(&self, endpoint: &Endpoint) -> bool {
        self.endpoints
            .iter()
            .position(|candidate| candidate.id == endpoint.id)
            .is_some_and(|index| self.endpoint_online(index))
    }

    /// The host's state as `herdr-gpui` / `sheprd` commands report it, in English.
    pub(crate) fn endpoint_status(&self, index: usize) -> &'static str {
        let Some(endpoint) = self.endpoints.get(index) else {
            return "connecting";
        };
        endpoint.status_with(self.live_at(index), self.endpoint_online(index))
    }

    /// The host's state as the device picker shows it.
    pub(crate) fn endpoint_status_label(&self, index: usize) -> String {
        let Some(endpoint) = self.endpoints.get(index) else {
            return fl!("endpoint-status", state = "connecting");
        };
        endpoint.status_label_with(self.live_at(index), self.endpoint_online(index))
    }

    fn chat_attached_on(&self, index: usize, endpoint: &Endpoint, host: &Host) -> bool {
        let selected = index == self.selected_endpoint;
        self.chats.panes().any(|pane| {
            pane.attached()
                && chat_belongs_to(
                    &pane.target.surface,
                    &pane.target.route,
                    selected,
                    &endpoint.connection.target,
                    host,
                )
        })
    }
}

/// The `herdr-core` / `tmux` host unambiguously owned by `endpoint`.
/// An explicit socket path may forward a daemon on another machine, so it must
/// not borrow this computer's local core, tmux, or local chat state while its
/// own daemon connection is down.
fn backend_host(endpoint: &Endpoint) -> Option<Host> {
    if matches!(endpoint.connection.target, ConnectTarget::Socket(_)) {
        return None;
    }
    Some(Host::of(&crate::browser::scope(endpoint)))
}

fn chat_belongs_to(
    surface: &Surface,
    route: &Route,
    selected: bool,
    target: &ConnectTarget,
    host: &Host,
) -> bool {
    match surface {
        Surface::Core(_) => *host == Host::Local,
        Surface::RemoteCore {
            host: pane_host, ..
        } => pane_host == host,
        Surface::Herdr => selected && route_matches_target(route, target),
    }
}

fn route_matches_target(route: &Route, target: &ConnectTarget) -> bool {
    match (route, target) {
        (Route::Local, ConnectTarget::Local | ConnectTarget::Session { .. }) => true,
        (Route::Ssh(route_host), ConnectTarget::Ssh { target, .. }) => route_host == target,
        (Route::Remote(route_target), target) => route_target == target,
        _ => false,
    }
}

#[cfg(test)]
mod tests;
