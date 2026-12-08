//! The app's side of notifications while it is closed (`sheprd-notify`):
//!
//! - it holds the posting lock once it hears its agents, so the daemon keeps
//!   quiet while the app runs and posts again once it quits or crashes;
//! - it has the daemon install or remove its user service whenever the
//!   notification settings may have changed (`sheprd-notify sync-service`,
//!   which reads them itself);
//! - it opens the agent a notification the daemon posted names, once a
//!   window shows it: a click on one can start the app before its windows
//!   listed their agents.

use super::Registry;
use crate::window::main_window::MainWindow;
use gpui::{App, Global};
use sheprd_backend::TerminalId;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// The daemon's file name beside the app's executable.
const PROGRAM: &str = if cfg!(windows) {
    "sheprd-notify.exe"
} else {
    "sheprd-notify"
};
/// How long a click waits for a window to show its agent.
const CLICK_WAIT: Duration = Duration::from_secs(15);

/// The app's hold on the posting lock, and a click waiting for its agent.
#[derive(Default)]
pub(super) struct Background {
    /// Held until the app exits. Taken once, off the UI thread; `Some(None)`
    /// when another app process holds it or it could not be taken.
    _posting: Option<Option<sheprd_notify::presence::Posting>>,
    asked: bool,
    click: Option<(TerminalId, Instant)>,
}

impl Global for Background {}

/// Takes the posting lock the first time the app hears its agents. Only the
/// user's own app does: tests and fixtures leave the registry uninstalled.
pub(crate) fn hold_posting(cx: &mut App) {
    if !cx.has_global::<Registry>() {
        return;
    }
    let background = cx.default_global::<Background>();
    if background.asked {
        return;
    }
    background.asked = true;
    let Some(path) = crate::preferences::state_dir().map(|dir| sheprd_notify::presence::path(&dir))
    else {
        return;
    };
    let take = cx
        .background_executor()
        .spawn(async move { sheprd_notify::presence::Posting::take(&path) });
    cx.spawn(async move |cx| {
        let taken = take.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Cannot take the notification lock; the daemon may post too");
            None
        });
        cx.update(|cx| cx.default_global::<Background>()._posting = Some(taken));
    })
    .detach();
}

/// A command running the daemon at `daemon` with the settings the app
/// reads: a configuration folder the app adopted from the login shell
/// (`XDG_CONFIG_HOME`) is passed on, since a desktop launch may lack it.
pub(crate) fn daemon_command(daemon: &std::path::Path) -> std::process::Command {
    let mut command = sheprd_client::new_command(daemon);
    if let Some(config_home) = sheprd_client::local_var("XDG_CONFIG_HOME") {
        command.env("XDG_CONFIG_HOME", config_home);
    }
    command
}

/// Lets go of the posting lock once the last main window closed: Settings
/// may keep the process running, but only main windows post, so the daemon
/// takes over. A main window that hears its agents takes it again.
pub(crate) fn release_posting_without_windows(cx: &mut App) {
    if MainWindow::all(cx).is_empty() && cx.has_global::<Background>() {
        let background = cx.global_mut::<Background>();
        background._posting = None;
        background.asked = false;
    }
}

/// The daemon and the app's executable it posts through, when the daemon
/// ships beside the app.
pub(crate) fn programs() -> Option<(PathBuf, PathBuf)> {
    let app = std::env::current_exe().ok()?;
    let daemon = app.parent()?.join(PROGRAM);
    daemon.is_file().then_some((daemon, app))
}

/// Whether this build may set up the user's service. A development build
/// would point the one service every Sheprd shares at its own checkout, so
/// it does only when `SHEPRD_NOTIFY_DEV` asks it to.
fn installs_service() -> bool {
    !cfg!(debug_assertions) || std::env::var_os("SHEPRD_NOTIFY_DEV").is_some()
}

/// Has the daemon install or remove its service as the settings now ask.
/// Off the UI thread; a no-op outside the user's own app, in a development
/// build, and where the daemon does not ship.
pub(crate) fn sync_service(cx: &App) {
    if !cx.has_global::<Registry>() || !installs_service() {
        return;
    }
    let sync = cx.background_executor().spawn(async move {
        let Some((daemon, app)) = programs() else {
            tracing::debug!("sheprd-notify is not beside the app; skipping its service");
            return;
        };
        let output = daemon_command(&daemon)
            .arg("sync-service")
            .arg("--app")
            .arg(&app)
            .stdin(std::process::Stdio::null())
            .output();
        match output {
            Ok(output) if output.status.success() => tracing::info!(
                said = %String::from_utf8_lossy(&output.stdout).trim(),
                "Notification service in line with the settings"
            ),
            Ok(output) => tracing::warn!(
                said = %String::from_utf8_lossy(&output.stderr).trim(),
                "Cannot set up the notification service"
            ),
            Err(error) => tracing::warn!(%error, "Cannot run sheprd-notify"),
        }
    });
    cx.spawn(async move |cx| {
        sync.await;
        cx.update(refresh_service_state);
    })
    .detach();
}

/// What `sheprd-notify status` last said, for Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ServiceState {
    /// This build ships no `sheprd-notify`.
    Missing,
    Running,
    /// Installed or wanted, but not running now.
    Stopped,
    /// Its last post failed, with what it said.
    Failed(String),
}

#[derive(Default)]
struct States {
    state: Option<ServiceState>,
    asking: bool,
}

impl Global for States {}

/// What the service last reported, once asked.
pub(crate) fn service_state(cx: &App) -> Option<ServiceState> {
    cx.try_global::<States>()?.state.clone()
}

/// Asks the service how it is doing, off the UI thread, and redraws the
/// windows once it answers. Only the user's own app asks.
pub(crate) fn refresh_service_state(cx: &mut App) {
    if !cx.has_global::<Registry>() || cx.default_global::<States>().asking {
        return;
    }
    cx.global_mut::<States>().asking = true;
    let ask = cx.background_executor().spawn(async move { ask_state() });
    cx.spawn(async move |cx| {
        let state = ask.await;
        cx.update(|cx| {
            let states = cx.global_mut::<States>();
            states.asking = false;
            states.state = Some(state);
            cx.refresh_windows();
        });
    })
    .detach();
}

fn ask_state() -> ServiceState {
    let Some((daemon, _)) = programs() else {
        return ServiceState::Missing;
    };
    let report = daemon_command(&daemon)
        .args(["status", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .and_then(|output| serde_json::from_slice::<serde_json::Value>(&output.stdout).ok());
    let Some(report) = report else {
        return ServiceState::Stopped;
    };
    state_of(&report)
}

/// The state a `status --json` report describes.
fn state_of(report: &serde_json::Value) -> ServiceState {
    if let Some(error) = report["error"].as_str() {
        return ServiceState::Failed(crate::notifications::safe_text(error, 200));
    }
    if report["running"].as_bool() == Some(true) {
        ServiceState::Running
    } else {
        ServiceState::Stopped
    }
}

/// Follows a change of the notification settings from `before` to `after`:
/// the service is set up or removed, and choosing system notifications asks
/// for the permission the daemon will need.
pub(crate) fn follow_settings(
    before: &crate::config::NotificationConfig,
    after: &crate::config::NotificationConfig,
    cx: &mut App,
) {
    if !cx.has_global::<Registry>()
        || (before.system, before.when_closed) == (after.system, after.when_closed)
    {
        return;
    }
    sync_service(cx);
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    if after.system && !before.system {
        crate::app_badge::ask_permission();
    }
}

/// Opens the agent `terminal`, which a notification the daemon posted names:
/// in a window that shows it, or, while a window has yet to list its agents,
/// once one does. Whether it opened or waits: an agent every window listed
/// without it is gone.
pub(super) fn open_unposted(terminal: TerminalId, cx: &mut App) -> bool {
    if open_in_a_window(&terminal, cx) {
        cx.activate(true);
        return true;
    }
    let windows = MainWindow::all(cx);
    let starting = windows.is_empty()
        || windows
            .iter()
            .any(|window| !window.read(cx).is_ok_and(|view| view.heard_core_agents()));
    if starting {
        cx.activate(true);
        cx.default_global::<Background>().click = Some((terminal, Instant::now()));
    }
    starting
}

/// Opens the agent a click waits for, once a window shows it. Call when a
/// window's list of agents changed.
pub(crate) fn open_waiting_click(cx: &mut App) {
    let Some((terminal, at)) = cx
        .try_global::<Background>()
        .and_then(|background| background.click.clone())
    else {
        return;
    };
    if at.elapsed() > CLICK_WAIT {
        cx.global_mut::<Background>().click = None;
        return;
    }
    if open_in_a_window(&terminal, cx) {
        cx.global_mut::<Background>().click = None;
    }
}

#[cfg(test)]
pub(crate) fn waiting_click_for_test(cx: &App) -> Option<TerminalId> {
    cx.try_global::<Background>()
        .and_then(|background| background.click.as_ref().map(|(id, _)| id.clone()))
}

fn open_in_a_window(terminal: &TerminalId, cx: &mut App) -> bool {
    let Some(window) = MainWindow::all(cx).into_iter().find(|window| {
        window
            .read(cx)
            .is_ok_and(|view| view.holds_core_agent(terminal, cx))
    }) else {
        return false;
    };
    super::core::open(window, terminal, cx)
}

#[cfg(test)]
mod tests {
    use super::{ServiceState, state_of};
    use serde_json::json;

    #[test]
    fn a_failed_post_outranks_running() {
        assert_eq!(state_of(&json!({"running": true})), ServiceState::Running);
        assert_eq!(state_of(&json!({"running": false})), ServiceState::Stopped);
        assert_eq!(
            state_of(&json!({"running": true, "error": "refused"})),
            ServiceState::Failed("refused".into())
        );
    }
}
