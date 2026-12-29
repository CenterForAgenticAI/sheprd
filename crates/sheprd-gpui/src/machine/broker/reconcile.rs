//! Startup reconciliation for the bundled `sheprd-machine-broker` service and
//! macOS `SheprdVMMenuBar.app` helper.
//!
//! When `Sheprd.app` updates on disk and relaunches, background helpers started
//! from the previous release can stay alive on the old binary. This module
//! detects stale helpers belonging to *this* app bundle and restarts them
//! cleanly once no active leases or machine installs would be disrupted.

use super::{
    CONNECT_READ_TIMEOUT, CONNECT_WRITE_TIMEOUT, ControlResult, broker_binary, run_broker_command,
    service_definition_path, sheprd_human_owner, verify_service_started,
};
use sheprd_machine_broker_client::{
    Client, Error as ClientError, paths,
    protocol::{ErrorCode, InstallInfo, MachineInfo, Reply, Request},
};
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", test))]
use std::time::SystemTime;

#[cfg(target_os = "macos")]
use super::{
    BrokerControlError, HANDOFF_STOP_POLL, MENUBAR_BUNDLE_ID, MenuBarLaunch, bundled_menubar_from,
    open_menubar_bundle, probe_service_status, socket_accepting, standalone_menubar_in,
};
#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2_app_kit::NSRunningApplication;
#[cfg(target_os = "macos")]
use std::{
    os::unix::fs::MetadataExt,
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

#[cfg(target_os = "macos")]
const MENUBAR_RESTART_STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// Result of checking whether a running `sheprd-machine-broker` needs a
/// restart to pick up an updated binary on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BrokerReconcile {
    /// No broker is answering on the socket (or the probe hit a transient I/O
    /// error), so nothing is restarted.
    Unreachable,
    /// Running broker already matches this app's release and capabilities.
    Current,
    /// Running broker is outdated, but active leases or an install are in
    /// flight; defer restart rather than interrupting agents.
    Busy,
    /// Running broker is outdated and idle; safe to restart in place.
    RestartNeeded,
}

/// Inspects a running `sheprd-vm-menubar` instance for staleness checks.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RunningMenuBar {
    pub(super) bundle_path: Option<PathBuf>,
    pub(super) executable_path: Option<PathBuf>,
    pub(super) launched_at: Option<SystemTime>,
}

/// Reconciles the bundled `sheprd-machine-broker` service (macOS & Linux) and
/// `SheprdVMMenuBar.app` (macOS) off the UI thread at startup:
///
/// 1. If the installed background broker service points to this app's bundled
///    `sheprd-machine-broker` and is running an older version with no active
///    leases or installs, restarts it in place.
/// 2. On macOS, if a stale bundled `SheprdVMMenuBar.app` from this app is
///    already running, restarts it quietly in the menu bar (`--background`)
///    even if `[machine] vm_menubar` is false; otherwise, when `vm_menubar` is
///    true and none is running, launches it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn reconcile_helpers_at_startup(vm_menubar: bool, cx: &mut gpui::App) {
    cx.background_executor()
        .spawn(async move {
            reconcile_broker_service();
            #[cfg(target_os = "macos")]
            reconcile_menubar_at_startup(vm_menubar);
            #[cfg(not(target_os = "macos"))]
            let _ = vm_menubar;
        })
        .detach();
}

/// Restarts an outdated, idle background `sheprd-machine-broker` service when
/// its service definition points to this app's bundled binary.
pub(super) fn reconcile_broker_service() {
    let Some(bin) = broker_binary() else {
        return;
    };
    let Some(def_path) = service_definition_path() else {
        return;
    };
    let Ok(definition) = std::fs::read_to_string(&def_path) else {
        return;
    };
    if !service_definition_points_to(&definition, &bin) {
        return;
    }
    let Ok(socket) = paths::default_socket_path() else {
        return;
    };
    let expected_release = crate::RELEASE_BUILD.then_some(crate::APP_VERSION);
    match broker_needs_restart_on_socket(&socket, expected_release) {
        BrokerReconcile::Unreachable | BrokerReconcile::Current => {}
        BrokerReconcile::Busy => {
            tracing::info!(
                "Bundled sheprd-machine-broker is outdated but has active leases or an install; deferring auto-restart"
            );
        }
        BrokerReconcile::RestartNeeded => {
            tracing::info!(
                program = %bin.display(),
                "Restarting outdated bundled sheprd-machine-broker service"
            );
            if let Err(error) = restart_broker_service(&bin) {
                tracing::warn!(%error, "Could not auto-restart outdated sheprd-machine-broker");
            }
        }
    }
}

fn restart_broker_service(bin: &Path) -> ControlResult<()> {
    run_broker_command(bin, &["service", "restart"])?;
    verify_service_started(bin)
}

/// Checks whether the broker answering `socket` is outdated relative to
/// `expected_release` (or lacks current capabilities) and whether it is idle.
pub(super) fn broker_needs_restart_on_socket(
    socket: &Path,
    expected_release: Option<&str>,
) -> BrokerReconcile {
    let Ok(mut client) = Client::connect(socket) else {
        return BrokerReconcile::Unreachable;
    };
    let _ = client.set_timeouts(CONNECT_WRITE_TIMEOUT, CONNECT_READ_TIMEOUT);
    let Ok((_, broker_version, _)) = client.hello(sheprd_human_owner()) else {
        return BrokerReconcile::Unreachable;
    };

    let version_mismatch = expected_release.is_some_and(|expected| expected != broker_version);
    let outdated = if version_mismatch {
        true
    } else {
        match client.call(&Request::Settings) {
            Ok(Reply::BrokerSettings { .. }) => false,
            Err(ClientError::Broker {
                code: ErrorCode::Unsupported | ErrorCode::InvalidRequest,
                ..
            }) => true,
            _ => return BrokerReconcile::Unreachable,
        }
    };
    if !outdated {
        return BrokerReconcile::Current;
    }

    match client.call(&Request::Status) {
        Ok(Reply::Status {
            machines, install, ..
        }) => {
            if status_is_busy(&machines, install.as_ref()) {
                BrokerReconcile::Busy
            } else {
                BrokerReconcile::RestartNeeded
            }
        }
        _ => BrokerReconcile::Unreachable,
    }
}

/// Returns true if any machine currently has an active driver, watcher, parked
/// agent lease, or an active OS install is in progress. Running VMs with no
/// active leases live in `sheprd-vm` and survive a broker restart untouched.
pub(super) fn status_is_busy(machines: &[MachineInfo], install: Option<&InstallInfo>) -> bool {
    if install.is_some_and(InstallInfo::running) {
        return true;
    }
    machines
        .iter()
        .any(|machine| machine.driver.is_some() || machine.watchers > 0 || machine.parked.is_some())
}

/// Checks whether the broker currently answering `socket` has any active
/// leases or an in-progress install.
#[cfg(target_os = "macos")]
fn socket_is_busy(socket: &Path) -> bool {
    let Ok(mut client) = Client::connect(socket) else {
        return false;
    };
    let _ = client.set_timeouts(CONNECT_WRITE_TIMEOUT, CONNECT_READ_TIMEOUT);
    matches!(
        client.call(&Request::Status),
        Ok(Reply::Status {
            machines, install, ..
        }) if status_is_busy(&machines, install.as_ref())
    )
}

/// Returns true if the LaunchAgent plist (macOS) or systemd unit (Linux)
/// configures `program` as its executable.
pub(super) fn service_definition_points_to(definition: &str, program: &Path) -> bool {
    let configured = {
        #[cfg(target_os = "macos")]
        {
            launchd_program_from_plist(definition)
        }
        #[cfg(not(target_os = "macos"))]
        {
            systemd_program_from_unit(definition)
        }
    };
    configured.is_some_and(|path| paths_match(&path, program))
}

/// Extracts the first `<string>` inside `<key>ProgramArguments</key>` from a
/// LaunchAgent plist generated by `sheprd-machine-broker service install`.
#[cfg(any(target_os = "macos", test))]
pub(super) fn launchd_program_from_plist(plist: &str) -> Option<PathBuf> {
    let key_idx = plist.find("<key>ProgramArguments</key>")?;
    let after_key = &plist[key_idx..];
    let array_idx = after_key.find("<array>")?;
    let after_array = &after_key[array_idx..];
    let start_tag = "<string>";
    let start = after_array.find(start_tag)? + start_tag.len();
    let end = after_array[start..].find("</string>")?;
    let raw = &after_array[start..start + end];
    let unescaped = xml_unescape(raw);
    (!unescaped.is_empty()).then(|| PathBuf::from(unescaped))
}

/// Extracts the executable path from `ExecStart=...` in a systemd user unit
/// generated by `sheprd-machine-broker service install`.
#[cfg(any(not(target_os = "macos"), test))]
pub(super) fn systemd_program_from_unit(unit: &str) -> Option<PathBuf> {
    let line = unit
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("ExecStart="))?;
    let trimmed = line.trim_start();
    let token = if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => out.push(chars.next()?),
                '%' => {
                    if chars.clone().next() == Some('%') {
                        chars.next();
                    }
                    out.push('%');
                }
                other => out.push(other),
            }
        }
        out
    } else {
        trimmed.split_whitespace().next()?.replace("%%", "%")
    };
    (!token.is_empty()).then(|| PathBuf::from(token))
}

#[cfg(any(target_os = "macos", test))]
fn xml_unescape(input: &str) -> String {
    input
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
}

fn paths_match(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Detects whether a running `SheprdVMMenuBar.app` instance belongs to this
/// app's bundled helper and is running a binary older than the one on disk.
///
/// Standalone installs (`/Applications/SheprdVMMenuBar.app`) and helpers
/// belonging to another existing `Sheprd.app` (for example `/Applications/Sheprd.app`
/// while running a dev build from `target/debug/`) are never marked stale.
#[cfg(any(target_os = "macos", test))]
pub(super) fn is_stale_bundled_menubar(
    instance: &RunningMenuBar,
    bundled: &Path,
    bundled_stamp: Option<SystemTime>,
    standalone: Option<&Path>,
) -> bool {
    if let Some(standalone) = standalone
        && instance
            .bundle_path
            .as_deref()
            .is_some_and(|path| paths_match(path, standalone))
    {
        return false;
    }

    let bundled_exe = bundled.join("Contents/MacOS/sheprd-vm-menubar");
    let matches_bundled = instance
        .bundle_path
        .as_deref()
        .is_some_and(|path| paths_match(path, bundled))
        || instance
            .executable_path
            .as_deref()
            .is_some_and(|path| paths_match(path, &bundled_exe));
    if matches_bundled {
        return matches!(
            (instance.launched_at, bundled_stamp),
            (Some(launched), Some(stamp)) if stamp > launched
        );
    }

    // After an atomic app-bundle swap (`Sheprd.app` moved to backup then
    // deleted), LaunchServices may report either no executable URL or the
    // vanished backup path under the same parent directory (e.g. `/Applications`).
    let exe_missing = instance
        .executable_path
        .as_deref()
        .is_none_or(|path| !path.exists());
    if !exe_missing {
        return false;
    }
    match instance.bundle_path.as_deref() {
        None => true,
        Some(path) => path_is_vanished_sibling_helper(path, bundled),
    }
}

#[cfg(any(target_os = "macos", test))]
fn path_is_vanished_sibling_helper(candidate: &Path, bundled: &Path) -> bool {
    if candidate.exists() {
        return false;
    }
    let Some(candidate_parent) = enclosing_app_parent(candidate) else {
        return false;
    };
    let Some(bundled_parent) = enclosing_app_parent(bundled) else {
        return false;
    };
    paths_match(candidate_parent, bundled_parent)
}

/// For `.../Parent/Sheprd.app/Contents/Helpers/SheprdVMMenuBar.app`, returns
/// `.../Parent`. Returns `None` if `path` is not shaped like a bundled helper.
#[cfg(any(target_os = "macos", test))]
fn enclosing_app_parent(path: &Path) -> Option<&Path> {
    if path.file_name().and_then(|n| n.to_str()) != Some("SheprdVMMenuBar.app") {
        return None;
    }
    let helpers = path.parent()?;
    if helpers.file_name().and_then(|n| n.to_str()) != Some("Helpers") {
        return None;
    }
    let contents = helpers.parent()?;
    if contents.file_name().and_then(|n| n.to_str()) != Some("Contents") {
        return None;
    }
    let app = contents.parent()?;
    app.parent()
}

#[cfg(target_os = "macos")]
fn menubar_executable_stamp(bundled: &Path) -> Option<SystemTime> {
    let exe = bundled.join("Contents/MacOS/sheprd-vm-menubar");
    let meta = std::fs::metadata(&exe).ok()?;
    let mtime = meta.modified().ok();
    let ctime = u64::try_from(meta.ctime())
        .ok()
        .zip(u32::try_from(meta.ctime_nsec()).ok())
        .and_then(|(secs, nanos)| UNIX_EPOCH.checked_add(Duration::new(secs, nanos)));
    match (mtime, ctime) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(target_os = "macos")]
fn system_time_from_unix_secs(secs: f64) -> Option<SystemTime> {
    if !secs.is_finite() || secs < 0.0 {
        return None;
    }
    UNIX_EPOCH.checked_add(Duration::from_secs_f64(secs))
}

#[cfg(target_os = "macos")]
fn running_menubar_instances() -> Vec<(Retained<NSRunningApplication>, RunningMenuBar)> {
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &objc2_foundation::NSString::from_str(MENUBAR_BUNDLE_ID),
    );
    apps.iter()
        .map(|app| {
            let bundle_path = app
                .bundleURL()
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()));
            let executable_path = app
                .executableURL()
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()));
            let launched_at = app
                .launchDate()
                .and_then(|date| system_time_from_unix_secs(date.timeIntervalSince1970()));
            (
                app,
                RunningMenuBar {
                    bundle_path,
                    executable_path,
                    launched_at,
                },
            )
        })
        .collect()
}

/// Checks running `SheprdVMMenuBar.app` instances against this app's bundled
/// helper. If any stale bundled instance is found and safe to restart, stops
/// it cleanly, waits for exit, and relaunches the updated bundled helper with
/// `--background`. Returns `Ok(Some(MenuBarLaunch::Launched { standalone: false }))`
/// if restarted, `Ok(None)` if no stale bundled instance was restarted.
#[cfg(target_os = "macos")]
pub(super) fn restart_stale_menubar_if_needed() -> ControlResult<Option<MenuBarLaunch>> {
    let exe = std::env::current_exe().ok();
    let Some(bundled) = exe.as_deref().and_then(bundled_menubar_from) else {
        return Ok(None);
    };
    let Some(bundled_stamp) = menubar_executable_stamp(&bundled) else {
        return Ok(None);
    };
    let standalone = standalone_menubar_in(
        sheprd_client::local_path::home_dir().as_deref(),
        Some(&bundled),
    );

    let stale: Vec<Retained<NSRunningApplication>> = running_menubar_instances()
        .into_iter()
        .filter(|(_, info)| {
            is_stale_bundled_menubar(info, &bundled, Some(bundled_stamp), standalone.as_deref())
        })
        .map(|(app, _)| app)
        .collect();
    if stale.is_empty() {
        return Ok(None);
    }

    let (_, broker_service_running) = probe_service_status(broker_binary().as_deref());
    let socket = paths::default_socket_path().ok();
    if !broker_service_running && socket.as_deref().is_some_and(socket_is_busy) {
        tracing::info!(
            "Bundled SheprdVMMenuBar.app is outdated but its embedded broker has active leases or an install; deferring auto-restart"
        );
        return Ok(None);
    }

    tracing::info!(
        count = stale.len(),
        bundle = %bundled.display(),
        "Restarting outdated bundled SheprdVMMenuBar.app"
    );
    for app in &stale {
        let _ = app.terminate();
    }

    let deadline = Instant::now() + MENUBAR_RESTART_STOP_TIMEOUT;
    loop {
        let all_stopped = stale.iter().all(|app| app.isTerminated());
        let socket_ready =
            broker_service_running || socket.as_deref().is_none_or(|path| !socket_accepting(path));
        if all_stopped && socket_ready {
            break;
        }
        if Instant::now() >= deadline {
            return Err(BrokerControlError::CommandFailed {
                program: bundled.display().to_string(),
                detail: "timed out waiting for outdated SheprdVMMenuBar.app to exit".into(),
            });
        }
        thread::sleep(HANDOFF_STOP_POLL);
    }

    open_menubar_bundle(&bundled, true)?;
    Ok(Some(MenuBarLaunch::Launched { standalone: false }))
}

#[cfg(target_os = "macos")]
fn reconcile_menubar_at_startup(vm_menubar: bool) {
    match restart_stale_menubar_if_needed() {
        Ok(Some(_)) => return,
        Ok(None) => {}
        Err(error) => {
            tracing::warn!(%error, "Could not auto-restart outdated SheprdVMMenuBar.app");
            return;
        }
    }
    if vm_menubar && let Err(error) = super::launch_menubar() {
        tracing::debug!(%error, "Could not auto-launch SheprdVMMenuBar.app");
    }
}

#[cfg(test)]
mod tests;
