// i18n: migrated
use super::{ACTIVATION_TIMEOUT, LOCAL, Release, ReleasePhase};
use crate::{
    NavigationTarget, SheprdWindow,
    i18n::{Localize, fl},
};
use gpui::Context;
use sheprd_client::ConnectTarget;
use std::time::Instant;

impl SheprdWindow {
    pub(crate) fn select_endpoint(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        self.observe_nav_history(None, cx);
        if !self.switch_endpoint(id, cx) {
            return false;
        }
        self.catalog.choose(id);
        if let Some(error) = self.catalog.poll_write() {
            self.local_error = Some(fl!(
                "endpoint-save-selection-failed",
                error = error.localize()
            ));
            cx.notify();
        }
        self.observe_nav_history(None, cx);
        true
    }

    /// The installation this window's local endpoint belongs to. A development
    /// target lists the development catalog's sessions, not the release ones.
    pub(crate) fn local_development(&self) -> bool {
        matches!(
            self.endpoints[0].connection.target,
            ConnectTarget::Session {
                development: true,
                ..
            }
        )
    }

    /// Attach this window to another named local session. The local endpoint
    /// keeps its identity, so the session changes its target rather than adding
    /// an endpoint for every session on the machine.
    pub(crate) fn select_local_session(&mut self, name: &str, cx: &mut Context<Self>) {
        let target = ConnectTarget::Session {
            name: name.to_owned(),
            development: self.local_development(),
        };
        if self.selected_endpoint == 0 && self.endpoints[0].connection.target == target {
            return;
        }
        // Retarget before selecting: the poll loop reconnects endpoint zero, so
        // it must never still name the session it is leaving.
        if self.endpoints[0].connection.target != target {
            self.endpoints[0].retarget(target);
        }
        if self.selected_endpoint != 0 && !self.switch_endpoint(LOCAL, cx) {
            return;
        }
        // This is a deliberate move off any remote selection, which must not be
        // restored over it on the next launch.
        self.catalog.choose(LOCAL);
        self.reconnect(cx);
        // After the reconnect: resetting the connection clears the error slot.
        if let Some(error) = self.catalog.poll_write() {
            self.local_error = Some(fl!(
                "endpoint-save-selection-failed",
                error = error.localize()
            ));
        }
        cx.notify();
    }

    /// Attach this window to another session of a saved device. The device keeps
    /// its identity, so the session changes that endpoint's target rather than
    /// adding an endpoint for every session the host has.
    pub(crate) fn select_device_session(
        &mut self,
        id: &str,
        session: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == id && endpoint.enabled)
        else {
            return;
        };
        // Only a remote device has a session to name; the local endpoint has
        // its own path through `select_local_session`.
        let Some(host) = self.endpoints[index].connection.target.remote_host() else {
            return;
        };
        let target = host.target(session);
        if self.selected_endpoint == index && self.endpoints[index].connection.target == target {
            return;
        }
        // Retarget before switching, exactly as attaching to a local session
        // does: the poll loop reconnects this endpoint, so it must never still
        // name the session the window is leaving.
        let retargeted = self.endpoints[index].connection.target != target;
        if retargeted {
            self.endpoints[index].retarget(target);
        }
        if self.selected_endpoint != index && !self.switch_endpoint(id, cx) {
            return;
        }
        self.catalog.choose(id);
        // Only a session this device was not already on needs a new connection:
        // choosing the device itself keeps the transport it has, the way choosing
        // it from the picker does.
        if retargeted {
            self.reconnect(cx);
        }
        // After the reconnect: resetting the connection clears the error slot.
        if let Some(error) = self.catalog.poll_write() {
            self.local_error = Some(fl!(
                "endpoint-save-selection-failed",
                error = error.localize()
            ));
        }
        cx.notify();
    }

    pub(crate) fn can_switch_endpoint(&self, index: usize) -> bool {
        let Some(endpoint) = self.endpoints.get(index) else {
            return false;
        };
        endpoint.enabled
            && (index == self.selected_endpoint
                || !(index != 0
                    && self.endpoints[self.selected_endpoint]
                        .live
                        .status
                        .is_connected()
                    && self.endpoints[self.selected_endpoint]
                        .connection
                        .handle
                        .as_ref()
                        .is_some_and(|handle| !handle.is_disconnected())
                    && !self.endpoints[self.selected_endpoint].live.supports_surface))
    }

    pub(super) fn switch_endpoint(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.endpoints.iter().position(|e| e.id == id && e.enabled) else {
            return false;
        };
        if index == self.selected_endpoint {
            return true;
        }
        if !self.can_switch_endpoint(index) {
            self.local_error = Some(fl!("endpoint-surface-switching-unsupported"));
            cx.notify();
            return false;
        }
        self.leave_selected(Instant::now());
        self.release_selected();
        if index == 0 {
            // Local is the escape hatch and never waits on a remote release. An
            // unsent release must still retire its exact source transport.
            for release in &self.pending_releases {
                if let ReleasePhase::Deferred(handle) = &release.phase {
                    handle.disconnect();
                }
            }
            self.pending_releases.clear();
        }
        self.selected_endpoint = index;
        self.device_filter.follow(id);
        self.reset_selected(cx);
        // The picture kept for an outage is the previous endpoint's.
        self.presentation.clear();
        self.activation_deadline =
            (!self.endpoints[index].detached).then(|| Instant::now() + ACTIVATION_TIMEOUT);
        cx.notify();
        true
    }

    fn release_selected(&mut self) {
        let endpoint = &mut self.endpoints[self.selected_endpoint];
        // A handshake started with an active surface cannot be demoted without
        // its boot ID. Retire that attempt rather than let it finish in background.
        if endpoint.initial_surface
            && (endpoint.connection.handle.is_none() || endpoint.live.snapshot.is_none())
        {
            endpoint.stop();
            endpoint.retry_at = Instant::now();
            return;
        }
        if endpoint.initial_surface
            && let (Some(handle), Some(snapshot)) =
                (&endpoint.connection.handle, &endpoint.live.snapshot)
        {
            let mut release = Release {
                inbox: endpoint.connection.inbox.clone(),
                drained: endpoint.connection.drained.clone(),
                phase: ReleasePhase::Deferred(handle.clone()),
                boot: snapshot.boot_id.clone(),
            };
            if !release.resolved() {
                self.pending_releases.push(release);
            }
        } else if let Ok(mut state) = endpoint.connection.inbox.try_lock() {
            state.set_outer_focus(false);
            state.invalidate_surface();
        }
        endpoint.initial_surface = false;
        endpoint.live.invalidate_surface();
    }

    pub(crate) fn navigate_endpoint(
        &mut self,
        endpoint: &str,
        target: NavigationTarget<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.menu.page.is_some() {
            return false;
        }
        if !self.select_endpoint(endpoint, cx) {
            return false;
        }
        self.pending_toast = None;
        self.pending_navigation = None;
        // A workspace the app keeps for Herdr 2 needs no daemon to answer.
        if let NavigationTarget::Workspace(id) = target
            && self.focus_kept_workspace(id, cx)
        {
            return true;
        }
        if self.input_ready() {
            self.navigate(target, cx);
        } else {
            self.pending_navigation = Some((&target).into());
        }
        true
    }

    pub(crate) fn input_ready(&self) -> bool {
        self.pending_toast.is_none() && self.navigation_ready()
    }

    // A coherent surface permits the deferred navigation attempt, not terminal
    // input while its toast target is still waiting for inbox validation.
    pub(crate) fn navigation_ready(&self) -> bool {
        self.surface_activation_ready() && self.surface_matches_options()
    }

    /// Whether the daemon's frame is the size this client asked for. A
    /// mismatch means someone else resized the tab (a CLI, or another
    /// window): the size has to be asked for again, not only waited on.
    pub(crate) fn surface_matches_options(&self) -> bool {
        self.live.surface.as_ref().is_some_and(|surface| {
            surface.frame.width == self.options.surface_size.cols
                && surface.frame.height == self.options.surface_size.rows
        })
    }

    pub(crate) fn surface_activation_ready(&self) -> bool {
        self.endpoints[self.selected_endpoint]
            .connection
            .handle
            .is_some()
            && self.endpoints[self.selected_endpoint].surface_requested()
            && self.pending_releases.is_empty()
            && self.live.surface_ready()
    }
}
