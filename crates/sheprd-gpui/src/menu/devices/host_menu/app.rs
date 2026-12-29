// i18n: migrated
//! The device's own Sheprd app in its menu: whether it runs there, asked each
//! time the menu opens, and starting it.
use crate::i18n::{Localize, fl};
use crate::{SheprdWindow, window::Flash};
use gpui::Context;
use sheprd_client::{
    ConnectTarget, ScriptHost, SshLane,
    app_host::{self, AppState},
};
use std::sync::atomic::AtomicBool;

/// What is known of a device's app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostApp {
    /// The device could not say, or is paused and was not asked.
    Unknown,
    Checking,
    Starting,
    Known(AppState),
}

impl HostApp {
    /// Whether activating the row starts the app.
    pub(super) fn can_start(self) -> bool {
        self == Self::Known(AppState::Stopped)
    }

    pub(super) fn text(self) -> String {
        match self {
            Self::Unknown => fl!("host-menu-app-unknown"),
            Self::Checking => fl!("host-menu-app-checking"),
            Self::Starting => fl!("host-menu-app-starting"),
            Self::Known(AppState::Running) => fl!("host-menu-app-running"),
            Self::Known(AppState::Stopped) => fl!("host-menu-app-stopped"),
            Self::Known(AppState::NoDesktop) => fl!("host-menu-app-no-desktop"),
            Self::Known(AppState::Missing) => fl!("host-menu-app-missing"),
        }
    }
}

type Ask = fn(&str) -> sheprd_client::Result<AppState>;

/// Blocking: asks the SSH host `target`.
fn check(target: &str) -> sheprd_client::Result<AppState> {
    app_host::state(
        ScriptHost::Ssh(target, SshLane::Quick),
        None,
        &AtomicBool::new(false),
    )
}

/// Blocking: starts it on the SSH host `target`.
fn start(target: &str) -> sheprd_client::Result<AppState> {
    app_host::start(
        ScriptHost::Ssh(target, SshLane::Bulk),
        None,
        &AtomicBool::new(false),
    )
}

impl SheprdWindow {
    pub(super) fn host_app(&self, id: &str) -> HostApp {
        self.menu
            .host_apps
            .get(id)
            .copied()
            .unwrap_or(HostApp::Unknown)
    }

    /// The device's name and the SSH target it is reached by now.
    fn host_app_target(&self, id: &str) -> Option<(String, String)> {
        let endpoint = self.endpoints.iter().find(|endpoint| endpoint.id == id)?;
        match &endpoint.connection.target {
            ConnectTarget::Ssh { target, .. } => Some((endpoint.label.clone(), target.clone())),
            _ => None,
        }
    }

    /// Asks the device whether its app runs. Tests, whose devices are made
    /// up, dial nothing.
    pub(super) fn check_host_app(&mut self, id: &str, cx: &mut Context<Self>) {
        if cfg!(not(test)) {
            self.check_host_app_with(id, check, cx);
        }
    }

    pub(super) fn check_host_app_with(&mut self, id: &str, check: Ask, cx: &mut Context<Self>) {
        if matches!(self.host_app(id), HostApp::Checking | HostApp::Starting) {
            return;
        }
        if self.device_paused(id) {
            self.menu.host_apps.remove(id);
            return;
        }
        let Some((_, target)) = self.host_app_target(id) else {
            return;
        };
        self.menu.host_apps.insert(id.to_owned(), HostApp::Checking);
        cx.notify();
        let id = id.to_owned();
        let asked = cx
            .background_executor()
            .spawn(async move { check(&target) });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            let _ = this.update(cx, |this, cx| {
                let app = match result {
                    Ok(state) => HostApp::Known(state),
                    Err(error) => {
                        tracing::warn!(id, %error, "Cannot tell whether a device's Sheprd runs");
                        HostApp::Unknown
                    }
                };
                this.menu.host_apps.insert(id, app);
                cx.notify();
            });
        })
        .detach();
    }

    /// Starts the device's app when it is known not to run. The menu may
    /// close meanwhile, so a flash says how it ended.
    pub(super) fn start_host_app(&mut self, id: &str, cx: &mut Context<Self>) {
        self.start_host_app_with(id, start, cx);
    }

    pub(super) fn start_host_app_with(&mut self, id: &str, start: Ask, cx: &mut Context<Self>) {
        if !self.host_app(id).can_start() {
            return;
        }
        let Some((device, target)) = self.host_app_target(id) else {
            return;
        };
        self.menu.host_apps.insert(id.to_owned(), HostApp::Starting);
        cx.notify();
        let id = id.to_owned();
        let started = cx
            .background_executor()
            .spawn(async move { start(&target) });
        cx.spawn(async move |this, cx| {
            let result = started.await;
            let _ = this.update(cx, |this, cx| {
                let device = device.as_str();
                let (app, flash) = match result {
                    Ok(state) => (
                        HostApp::Known(state),
                        match state {
                            AppState::Running => {
                                Flash::success(fl!("host-menu-app-started", device = device))
                            }
                            AppState::Missing => {
                                Flash::warning(fl!("host-menu-app-start-missing", device = device))
                            }
                            AppState::NoDesktop | AppState::Stopped => Flash::warning(fl!(
                                "host-menu-app-start-no-desktop",
                                device = device
                            )),
                        },
                    ),
                    Err(error) => {
                        tracing::warn!(id, %error, "Cannot start a device's Sheprd");
                        // Still startable: the row offers it again.
                        (
                            HostApp::Known(AppState::Stopped),
                            Flash::warning(fl!(
                                "host-menu-app-start-failed",
                                device = device,
                                error = crate::Error::from(error).localize()
                            )),
                        )
                    }
                };
                this.menu.host_apps.insert(id, app);
                this.show_flash(flash, cx);
                cx.notify();
            });
        })
        .detach();
    }
}
