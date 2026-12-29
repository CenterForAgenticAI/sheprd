//! Startup reconciliation for the bundled `sheprd-machine-broker` service and
//! macOS `SheprdVMMenuBar.app` helper.
//!
//! When `Sheprd.app` updates on disk and relaunches, background helpers started
//! from the previous release can stay alive on the old binary. This module
//! detects stale helpers belonging to *this* app bundle and restarts them
//! cleanly once no active leases or machine installs would be disrupted.

use crate::machine::broker::{
    CONNECT_READ_TIMEOUT, CONNECT_WRITE_TIMEOUT, broker_binary, run_broker_command,
    service_definition_path, sheprd_human_owner, verify_service_started,
};
use sheprd_machine_broker_client::{
    Client, paths,
    protocol::{Reply, Request},
};
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", test))]
use std::time::SystemTime;

#[cfg(target_os = "macos")]
use crate::machine::broker::{
    BrokerControlError, ControlResult, HANDOFF_STOP_POLL, MENUBAR_BUNDLE_ID, MenuBarLaunch,
    bundled_menubar_from, launch_menubar, open_menubar_bundle, socket_accepting,
    standalone_menubar_in,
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

/// Only the installed service can authorize its own restart. A custom socket
/// can coexist with the menu bar's embedded broker on the default socket.
fn reconcile_broker_service() {
    if !crate::RELEASE_BUILD {
        return;
    }
    let Some(bin) = broker_binary() else { return };
    let Some(definition) =
        service_definition_path().and_then(|path| std::fs::read_to_string(path).ok())
    else {
        return;
    };
    #[cfg(target_os = "macos")]
    let args = launchd_arguments(&definition);
    #[cfg(target_os = "linux")]
    let args = systemd_arguments(&definition);
    let Some(socket) = args.and_then(|args| service_socket(&args, &bin)) else {
        return;
    };
    let Some(pid) = service_pid(&bin) else { return };
    let Some(mut client) = connect_to_process(&socket, pid) else {
        return;
    };
    let Ok((_, version, _)) = client.hello(sheprd_human_owner()) else {
        return;
    };
    if !older_release(&version, crate::APP_VERSION) {
        return;
    }
    if !reserve_restart(&mut client) {
        tracing::info!("Broker busy or missing restart support; deferring automatic restart");
        return;
    }
    // Keep the dedicated connection alive until the service manager returns.
    if let Err(error) = run_broker_command(&bin, &["service", "restart"]) {
        tracing::warn!(%error, "Could not auto-restart outdated sheprd-machine-broker");
        return;
    }
    drop(client);
    if let Err(error) = verify_service_started(&bin, Some(&socket)) {
        tracing::warn!(%error, "Broker did not come back after automatic restart");
    }
}

fn older_release(running: &str, expected: &str) -> bool {
    matches!(
        (sheprd_client::parse_release_version(running), sheprd_client::parse_release_version(expected)),
        (Some(old), Some(new)) if old < new
    )
}

fn service_pid(bin: &Path) -> Option<u32> {
    let output = run_broker_command(bin, &["service", "status"]).ok()?;
    let pid = output
        .strip_prefix("installed=true running=true pid=")?
        .split_whitespace()
        .next()?;
    pid.parse().ok().filter(|pid| *pid > 0)
}

fn connect_to_process(socket: &Path, pid: u32) -> Option<Client> {
    let mut client = Client::connect(socket).ok()?;
    if client.peer_pid() != Some(pid) {
        return None;
    }
    client
        .set_timeouts(CONNECT_WRITE_TIMEOUT, CONNECT_READ_TIMEOUT)
        .ok()?;
    Some(client)
}

fn reserve_restart(client: &mut Client) -> bool {
    matches!(
        client.call(&Request::PrepareRestart),
        Ok(Reply::RestartReady)
    )
}

/// Accept only the option pairs generated by ServiceConfig::arguments.
fn service_socket(args: &[String], bin: &Path) -> Option<PathBuf> {
    let [program, action, options @ ..] = args else {
        return None;
    };
    if action != "serve" || !paths_match(Path::new(program), bin) {
        return None;
    }
    let mut socket = None;
    let (pairs, remainder) = options.as_chunks::<2>();
    for [flag, value] in pairs {
        match flag.as_str() {
            "--socket" if socket.is_none() && !value.is_empty() => {
                socket = Some(PathBuf::from(value))
            }
            "--mcp-http" | "--tokens" => {}
            _ => return None,
        }
    }
    if !remainder.is_empty() {
        return None;
    }
    socket.or_else(|| paths::default_socket_path().ok())
}

#[cfg(any(target_os = "macos", test))]
fn launchd_arguments(plist: &str) -> Option<Vec<String>> {
    let (_, after_key) = plist.split_once("<key>ProgramArguments</key>")?;
    let (mut array, _) = after_key
        .trim_start()
        .strip_prefix("<array>")?
        .split_once("</array>")?;
    let mut args = Vec::new();
    while !array.trim().is_empty() {
        let (arg, rest) = array
            .trim_start()
            .strip_prefix("<string>")?
            .split_once("</string>")?;
        args.push(xml_unescape(arg));
        array = rest;
    }
    Some(args)
}

#[cfg(any(target_os = "linux", test))]
fn systemd_arguments(unit: &str) -> Option<Vec<String>> {
    let mut commands = unit
        .lines()
        .filter_map(|line| line.trim().strip_prefix("ExecStart="));
    let mut line = commands.next()?;
    if commands.next().is_some() {
        return None;
    }
    let mut args = Vec::new();
    while !line.trim().is_empty() {
        let mut chars = line.trim_start().strip_prefix('"')?.chars();
        let mut arg = String::new();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => match chars.next()? {
                    ch @ ('\\' | '"') => arg.push(ch),
                    _ => return None,
                },
                '%' if chars.next()? == '%' => arg.push('%'),
                '%' => return None,
                ch => arg.push(ch),
            }
        }
        args.push(arg);
        line = chars.as_str();
    }
    Some(args)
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

    // A shared bundle identifier alone cannot distinguish a standalone copy.
    let Some(candidate) = instance.bundle_path.as_deref() else {
        return false;
    };
    if instance
        .executable_path
        .as_deref()
        .is_some_and(|exe| exe != candidate.join("Contents/MacOS/sheprd-vm-menubar"))
    {
        return false;
    }
    is_update_backup(candidate, bundled)
}

#[cfg(any(target_os = "macos", test))]
fn is_update_backup(candidate: &Path, bundled: &Path) -> bool {
    let suffix = Path::new("Contents/Helpers/SheprdVMMenuBar.app");
    if !candidate.ends_with(suffix) || !bundled.ends_with(suffix) {
        return false;
    }
    let (Some(old), Some(current)) = (candidate.ancestors().nth(3), bundled.ancestors().nth(3))
    else {
        return false;
    };
    let (Some(parent), Some(name)) = (
        current.parent(),
        current.file_name().and_then(|n| n.to_str()),
    ) else {
        return false;
    };
    // The updater keeps the previous installation in a private staging directory.
    if old
        .file_name()
        .is_some_and(|n| n == "previous-installation")
    {
        return name == "Sheprd.app"
            && old.parent().is_some_and(|stage| {
                stage
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(".herdr-update-"))
                    && stage.parent().is_some_and(|dir| paths_match(dir, parent))
            });
    }
    old.parent().is_some_and(|dir| paths_match(dir, parent))
        && old
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(&format!(".{name}.backup-")))
        && matches!(candidate.try_exists(), Ok(false))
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
    UNIX_EPOCH.checked_add(Duration::try_from_secs_f64(secs).ok()?)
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
    // Never let one instance authorize terminating another.
    let [app] = stale.as_slice() else {
        return Ok(None);
    };
    let Ok(pid) = u32::try_from(app.processIdentifier()) else {
        return Ok(None);
    };
    let Ok(socket) = paths::default_socket_path() else {
        return Ok(None);
    };
    if !default_menubar_invocation(pid) {
        return Ok(None);
    }
    let Ok(mut guard) = Client::connect(&socket) else {
        return Ok(None);
    };
    let Some(peer) = guard.peer_pid() else {
        return Ok(None);
    };
    let embedded = peer == pid;
    // A client-only menu bar leaves the managed broker's socket open.
    if !embedded && broker_binary().as_deref().and_then(service_pid) != Some(peer) {
        return Ok(None);
    }
    if guard
        .set_timeouts(CONNECT_WRITE_TIMEOUT, CONNECT_READ_TIMEOUT)
        .is_err()
    {
        return Ok(None);
    }
    if !reserve_restart(&mut guard) {
        tracing::info!(
            "Bundled SheprdVMMenuBar.app is outdated but the broker is busy or unavailable; deferring auto-restart"
        );
        return Ok(None);
    }

    if !stop_stale_menubar(app, &bundled, embedded.then_some(&socket))? {
        return Ok(None);
    }
    drop(guard);
    open_menubar_bundle(&bundled, true)?;
    Ok(Some(MenuBarLaunch::Launched { standalone: false }))
}

#[cfg(target_os = "macos")]
fn default_menubar_invocation(pid: u32) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    system
        .process(pid)
        .is_some_and(|process| match process.cmd() {
            [_] => true,
            [_, arg] => arg == "--background",
            _ => false,
        })
}

#[cfg(target_os = "macos")]
fn stop_stale_menubar(
    app: &NSRunningApplication,
    bundled: &Path,
    embedded_socket: Option<&Path>,
) -> ControlResult<bool> {
    tracing::info!(
        bundle = %bundled.display(),
        "Restarting outdated bundled SheprdVMMenuBar.app"
    );
    if !app.terminate() {
        return Ok(false);
    }

    let deadline = Instant::now() + MENUBAR_RESTART_STOP_TIMEOUT;
    loop {
        if app.isTerminated() && embedded_socket.is_none_or(|path| !socket_accepting(path)) {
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

    Ok(true)
}

#[cfg(target_os = "macos")]
fn reconcile_menubar_at_startup(vm_menubar: bool) {
    let result = if vm_menubar {
        launch_menubar().map(Some)
    } else {
        restart_stale_menubar_if_needed()
    };
    if let Err(error) = result {
        tracing::warn!(%error, "Could not reconcile SheprdVMMenuBar.app");
    }
}

#[cfg(test)]
mod tests;
