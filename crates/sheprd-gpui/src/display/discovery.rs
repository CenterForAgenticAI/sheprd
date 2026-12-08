//! Off-UI-thread discovery of streamable displays on local and remote hosts.
//!
//! Runs `sheprd-acp display list --json` on the host's route (local process,
//! `SshLane::Quick`, Cloud, or WSL), caches results for 15 seconds per host,
//! and filters local-host discovery strictly to attached Android devices.

use crate::chat::Route;
use gpui::{App, AsyncApp, Global};
use sheprd_chat_protocol::screen::{DisplayDescriptor, DisplayInventory, DisplayKind};
use std::{
    collections::HashMap,
    process::Stdio,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// How long a host's discovered display list stays fresh before re-probing.
const CACHE_TTL: Duration = Duration::from_secs(15);
/// Minimum cooldown after a failed or unsupported probe before retrying.
const FAILURE_BACKOFF: Duration = Duration::from_secs(30);
/// Hard cap on stdout bytes read from `sheprd-acp display list --json`.
const MAX_LIST_OUTPUT: usize = 64 * 1024;

/// Stable key identifying a host route in the discovery cache.
pub(crate) fn route_key(route: &Route) -> String {
    match route {
        Route::Local => "local".to_owned(),
        Route::Ssh(host) => format!("ssh:{host}"),
        Route::Remote(target) => format!("remote:{target:?}"),
    }
}

/// Human-friendly label for a route.
pub(crate) fn route_label(route: &Route) -> String {
    match route {
        Route::Local => "This computer".to_owned(),
        Route::Ssh(host) => host.clone(),
        Route::Remote(sheprd_client::ConnectTarget::Wsl { distro, .. }) => distro.clone(),
        #[cfg(feature = "cloud")]
        Route::Remote(sheprd_client::ConnectTarget::Cloud { machine, .. }) => machine.clone(),
        Route::Remote(_) => "Remote host".to_owned(),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct HostDiscovery {
    pub(crate) displays: Vec<DisplayDescriptor>,
    pub(crate) unsupported: bool,
    pub(crate) updated_at: Instant,
    pub(crate) in_flight: bool,
}

#[derive(Default)]
struct DiscoveryCache {
    hosts: HashMap<String, HostDiscovery>,
    version: u64,
}

impl Global for DiscoveryCache {}

/// Monotonic version bumped whenever any host's discovered display list changes.
pub(crate) fn cache_version(cx: &App) -> u64 {
    cx.try_global::<DiscoveryCache>()
        .map_or(0, |cache| cache.version)
}

/// Returns all currently cached displays across all probed hosts (`route_key -> entry`).
pub(crate) fn snapshot_all(cx: &App) -> Vec<(String, Vec<DisplayDescriptor>)> {
    let Some(cache) = cx.try_global::<DiscoveryCache>() else {
        return Vec::new();
    };
    cache
        .hosts
        .iter()
        .filter(|(_, entry)| !entry.displays.is_empty())
        .map(|(key, entry)| (key.clone(), entry.displays.clone()))
        .collect()
}

/// Returns cached displays for `route` and triggers a background refresh if stale.
pub(crate) fn displays_for_route(route: &Route, cx: &mut App) -> (Vec<DisplayDescriptor>, bool) {
    let key = route_key(route);
    let now = Instant::now();
    let (cached, unsupported, should_refresh) = {
        let cache = cx.default_global::<DiscoveryCache>();
        if let Some(entry) = cache.hosts.get(&key) {
            let ttl = if entry.unsupported {
                FAILURE_BACKOFF
            } else {
                CACHE_TTL
            };
            let stale = !entry.in_flight && now.saturating_duration_since(entry.updated_at) >= ttl;
            (entry.displays.clone(), entry.unsupported, stale)
        } else {
            (Vec::new(), false, true)
        }
    };
    if should_refresh {
        refresh_route(route.clone(), false, cx);
    }
    (cached, unsupported)
}

/// Forces an off-UI-thread probe of `route`'s displays (e.g. when the user clicks
/// refresh or opens the target switcher).
pub(crate) fn refresh_route(route: Route, force: bool, cx: &mut App) {
    let key = route_key(&route);
    let now = Instant::now();
    {
        let cache = cx.default_global::<DiscoveryCache>();
        if let Some(entry) = cache.hosts.get_mut(&key) {
            if entry.in_flight {
                return;
            }
            if !force && now.saturating_duration_since(entry.updated_at) < Duration::from_secs(2) {
                return;
            }
            entry.in_flight = true;
        } else {
            cache.hosts.insert(
                key.clone(),
                HostDiscovery {
                    displays: Vec::new(),
                    unsupported: false,
                    updated_at: now.checked_sub(CACHE_TTL).unwrap_or(now),
                    in_flight: true,
                },
            );
        }
    }

    let bg = cx.background_executor().clone();
    let route_bg = route.clone();
    let fetched = bg.spawn(async move { probe_blocking(&route_bg) });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let outcome = fetched.await;
        cx.update(|cx| {
            let cache = cx.default_global::<DiscoveryCache>();
            let now = Instant::now();
            let (new_displays, unsupported) = match outcome {
                ProbeOutcome::Found(list) => (list, false),
                ProbeOutcome::Unsupported => (Vec::new(), true),
                ProbeOutcome::Failed => {
                    let prev = cache
                        .hosts
                        .get(&key)
                        .map(|e| e.displays.clone())
                        .unwrap_or_default();
                    (prev, false)
                }
            };
            let changed = cache
                .hosts
                .get(&key)
                .is_none_or(|e| e.displays != new_displays || e.unsupported != unsupported);
            cache.hosts.insert(
                key,
                HostDiscovery {
                    displays: new_displays,
                    unsupported,
                    updated_at: now,
                    in_flight: false,
                },
            );
            if changed {
                cache.version = cache.version.wrapping_add(1);
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

enum ProbeOutcome {
    Found(Vec<DisplayDescriptor>),
    Unsupported,
    Failed,
}

/// Blocking host probe executed strictly on a background worker thread.
pub(crate) fn probe_blocking_list(route: &Route) -> Result<Vec<DisplayDescriptor>, String> {
    match probe_blocking(route) {
        ProbeOutcome::Found(list) => Ok(list),
        ProbeOutcome::Unsupported => Err(
            "sheprd-acp on this host does not support `display` yet; update sheprd-acp there"
                .to_owned(),
        ),
        ProbeOutcome::Failed => Err("could not list displays on this host".to_owned()),
    }
}

fn probe_blocking(route: &Route) -> ProbeOutcome {
    let is_local = matches!(route, Route::Local);
    let output = match route {
        Route::Local => {
            let Some(program) = locate_local_acp() else {
                return ProbeOutcome::Unsupported;
            };
            let Ok(out) = sheprd_client::new_command(&program)
                .args(["display", "list", "--json"])
                .stdin(Stdio::null())
                .stderr(Stdio::piped())
                .output()
            else {
                return ProbeOutcome::Failed;
            };
            out
        }
        Route::Ssh(host) => {
            let script = crate::chat::remote_program_script("display list --json");
            let Ok((mut cmd, _chan)) = sheprd_client::shared_script_command_until(
                host,
                &script,
                sheprd_client::SshLane::Quick,
                Instant::now() + Duration::from_secs(12),
                || false,
            ) else {
                return ProbeOutcome::Failed;
            };
            let Ok(out) = cmd.stdin(Stdio::null()).stderr(Stdio::piped()).output() else {
                return ProbeOutcome::Failed;
            };
            out
        }
        Route::Remote(target) => {
            let script = crate::chat::remote_program_script("display list --json");
            let stop = AtomicBool::new(false);
            let Ok(mut cmd) = build_remote_command(target, &script, &stop) else {
                return ProbeOutcome::Failed;
            };
            let Ok(out) = cmd.stdin(Stdio::null()).stderr(Stdio::piped()).output() else {
                return ProbeOutcome::Failed;
            };
            out
        }
    };

    match output.status.code() {
        Some(0) => {}
        Some(2) | Some(127) => return ProbeOutcome::Unsupported,
        _ => return ProbeOutcome::Failed,
    }
    if output.stdout.len() > MAX_LIST_OUTPUT {
        return ProbeOutcome::Failed;
    }
    let Ok(inv) = serde_json::from_slice::<DisplayInventory>(&output.stdout) else {
        return ProbeOutcome::Failed;
    };
    let filtered = filter_for_locality(inv.displays, is_local);
    ProbeOutcome::Found(filtered)
}

/// On the local machine, only surface attached Android devices (never a
/// redundant mirror of the user's own desktop inside a local chat).
pub(crate) fn filter_for_locality(
    displays: Vec<DisplayDescriptor>,
    is_local: bool,
) -> Vec<DisplayDescriptor> {
    if is_local {
        displays
            .into_iter()
            .filter(|d| d.kind == DisplayKind::AndroidDevice)
            .collect()
    } else {
        displays
    }
}

pub(crate) fn locate_local_acp() -> Option<std::path::PathBuf> {
    let primary = if cfg!(windows) {
        "sheprd-acp.exe"
    } else {
        "sheprd-acp"
    };
    let legacy = if cfg!(windows) {
        "herdr-acp.exe"
    } else {
        "herdr-acp"
    };
    crate::bundled::locate(primary).or_else(|| crate::bundled::locate(legacy))
}

pub(crate) fn build_remote_command(
    target: &sheprd_client::ConnectTarget,
    script: &str,
    #[cfg_attr(not(feature = "cloud"), allow(unused_variables))] stop: &AtomicBool,
) -> std::io::Result<std::process::Command> {
    match target {
        sheprd_client::ConnectTarget::Wsl { distro, .. } => {
            sheprd_client::wsl::script_command(distro, script).map_err(std::io::Error::other)
        }
        #[cfg(feature = "cloud")]
        sheprd_client::ConnectTarget::Cloud {
            provider,
            account,
            id,
            ..
        } => sheprd_remote::cloud::with_command(*provider, account, id, stop, |mut cmd| {
            cmd.arg(format!("/bin/sh -c {}", sheprd_client::shell_quote(script)));
            cmd
        }),
        _ => Err(std::io::ErrorKind::Unsupported.into()),
    }
}
