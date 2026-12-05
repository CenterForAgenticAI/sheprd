//! Surface-release fence when switching away from an active remote endpoint.

use crate::state::LiveState;
use sheprd_client::ClientHandle;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

pub(crate) struct Release {
    pub(crate) inbox: Arc<Mutex<LiveState>>,
    pub(crate) drained: Arc<AtomicBool>,
    pub(crate) phase: ReleasePhase,
    pub(crate) boot: String,
}

pub(crate) enum ReleasePhase {
    Deferred(ClientHandle),
    Sent(String),
    Disconnecting,
}

impl Release {
    pub(super) fn resolved(&mut self) -> bool {
        // Disconnect() requests shutdown; only the event receiver closing proves
        // that this generation's transport is gone. Catalog removal alone is not
        // sufficient evidence to let another surface take ownership.
        if self.drained.load(Ordering::Acquire) {
            return true;
        }
        let Ok(mut state) = self.inbox.try_lock() else {
            return false;
        };
        if let ReleasePhase::Deferred(handle) = &self.phase {
            // Queue and register under the same lock, but never wait for that lock
            // on the UI thread. The destination stays fenced until acknowledgement.
            if !state.status.is_connected()
                || state
                    .snapshot
                    .as_ref()
                    .is_none_or(|s| s.boot_id != self.boot)
            {
                handle.disconnect();
                self.phase = ReleasePhase::Disconnecting;
                return false;
            }
            state.set_outer_focus(false);
            state.invalidate_surface();
            state.dirty = true;
            let result = handle
                .set_focus(&self.boot, false)
                .and_then(|()| handle.set_surface_active(&self.boot, false));
            match result {
                Ok(request) => {
                    state.activation = Some(crate::state::SurfaceActivation {
                        request: request.clone(),
                        boot: self.boot.clone(),
                        revision: None,
                        failed: false,
                        focus: None,
                        active: false,
                    });
                    self.phase = ReleasePhase::Sent(request);
                }
                Err(_) => {
                    handle.disconnect();
                    self.phase = ReleasePhase::Disconnecting;
                }
            }
        }
        match &self.phase {
            ReleasePhase::Sent(request) => state.activation.as_ref().is_some_and(|a| {
                a.request == *request
                    && a.boot == self.boot
                    && !a.active
                    && !a.failed
                    && a.revision.is_some()
            }),
            _ => false,
        }
    }
}
