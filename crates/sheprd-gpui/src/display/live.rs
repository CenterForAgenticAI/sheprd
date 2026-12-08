//! Live display session registry, single-frame fallback capture, and remote
//! snapshot generation for paired phones (`Home.displays`).

use super::{
    actions::DetectedDisplayAction,
    discovery::{self, build_remote_command, locate_local_acp, route_key, route_label},
    stream,
};
use crate::{
    chat::Route,
    machine::live::{ActionKind, CapturedFrame, MachineAction},
};
use base64::Engine as _;
use gpui::{App, AsyncApp, Global, Task};
use serde::Deserialize;
use sheprd_chat_protocol::screen::{
    DisplayDescriptor, DisplayKind, DisplayTargetSpec, validate_jpeg_dimensions,
};
use sheprd_remote_control::control::machines::{
    FrameAnswer, FrameFailure, MAX_ACTION_CHARS, MAX_FRAME_JPEG_BYTES, MAX_LINKS_PER_MACHINE,
    normalize_quality, normalize_width,
};
use std::{
    collections::{BTreeMap, HashMap},
    process::Stdio,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

const CACHE_TTL: Duration = Duration::from_millis(200);
const MAX_CACHED: usize = 16;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct FrameCacheKey {
    route_key: String,
    target: String,
    width: u32,
    quality: u8,
}

#[derive(Clone)]
struct CachedFrame {
    hash: String,
    width: u32,
    height: u32,
    jpeg: Arc<[u8]>,
    captured_at: Instant,
}

/// Active display target selected for a chat pane.
#[derive(Clone, Debug)]
pub(crate) struct PaneDisplayState {
    pub(crate) route: Route,
    pub(crate) target: String,
    pub(crate) descriptor: DisplayDescriptor,
}

#[derive(Default)]
pub(crate) struct LiveDisplays {
    panes: HashMap<String, PaneDisplayState>,
    routes: HashMap<String, Route>,
    actions: HashMap<(String, String), MachineAction>,
    last_entry_seq: HashMap<String, u64>,
    cache: HashMap<FrameCacheKey, CachedFrame>,
    version: u64,
}

impl Global for LiveDisplays {}

pub(crate) fn registry_version(cx: &App) -> u64 {
    let live_v = cx.try_global::<LiveDisplays>().map_or(0, |l| l.version);
    let disc_v = discovery::cache_version(cx);
    live_v.wrapping_add(disc_v)
}

/// Records the active display target bound to `pane_id` and remembers its `Route`
/// so paired phone frame requests can reach it.
pub(crate) fn note_pane_target(
    pane_id: &str,
    route: Route,
    descriptor: DisplayDescriptor,
    cx: &mut App,
) {
    let rkey = route_key(&route);
    let live = cx.default_global::<LiveDisplays>();
    live.routes.insert(rkey, route.clone());
    let changed = live.panes.get(pane_id).is_none_or(|prev| {
        prev.target != descriptor.id || prev.descriptor.state != descriptor.state
    });
    live.panes.insert(
        pane_id.to_owned(),
        PaneDisplayState {
            route,
            target: descriptor.id.clone(),
            descriptor,
        },
    );
    if changed {
        live.version = live.version.wrapping_add(1);
    }
}

/// Records a detected `adb` action from a chat transcript so click ripples fire
/// and mobile "On action" viewers fetch a fresh frame.
pub(crate) fn note_transcript_action(
    pane_id: &str,
    route: &Route,
    target: &str,
    detected: &DetectedDisplayAction,
    cx: &mut App,
) {
    let rkey = route_key(route);
    let live = cx.default_global::<LiveDisplays>();
    if live
        .last_entry_seq
        .get(pane_id)
        .is_some_and(|&seen| seen >= detected.entry_seq)
    {
        return;
    }
    live.last_entry_seq
        .insert(pane_id.to_owned(), detected.entry_seq);
    let sanitized: String = detected
        .label
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_ACTION_CHARS)
        .collect();
    let key = (rkey, target.to_owned());
    let next_seq = live
        .actions
        .get(&key)
        .map_or(1, |a| a.seq.saturating_add(1));
    live.actions.insert(
        key,
        MachineAction {
            seq: next_seq,
            kind: detected.kind.clone(),
            label: sanitized,
            at: Instant::now(),
        },
    );
    live.version = live.version.wrapping_add(1);
}

pub(crate) fn last_action(route: &Route, target: &str, cx: &App) -> Option<MachineAction> {
    let key = (route_key(route), target.to_owned());
    cx.try_global::<LiveDisplays>()
        .and_then(|live| live.actions.get(&key).cloned())
}

/// Resolves the best default display from `available` given optional `adb` transcript hints.
pub(crate) fn pick_default_display<'a>(
    available: &'a [DisplayDescriptor],
    detected: Option<&DetectedDisplayAction>,
) -> Option<&'a DisplayDescriptor> {
    if let Some(serial) = detected.and_then(|d| d.serial.as_deref())
        && let Some(exact) = available
            .iter()
            .find(|d| d.serial.as_deref() == Some(serial))
    {
        return Some(exact);
    }
    if detected.is_some_and(|d| d.prefers_android)
        && let Some(android) = available
            .iter()
            .find(|d| d.kind == DisplayKind::AndroidDevice && d.online)
            .or_else(|| {
                available
                    .iter()
                    .find(|d| d.kind == DisplayKind::AndroidDevice)
            })
    {
        return Some(android);
    }
    // Prefer an online Android device or online host display.
    available
        .iter()
        .find(|d| d.kind == DisplayKind::AndroidDevice && d.online)
        .or_else(|| {
            available
                .iter()
                .find(|d| d.kind == DisplayKind::HostDisplay && d.online)
        })
        .or_else(|| available.first())
}

/// Resolves a stored route by its `route_key` for incoming mobile frame asks.
pub(crate) fn route_for_key(key: &str, cx: &App) -> Option<Route> {
    if key == "local" {
        return Some(Route::Local);
    }
    if let Some(ssh) = key.strip_prefix("ssh:") {
        return Some(Route::Ssh(ssh.to_owned()));
    }
    cx.try_global::<LiveDisplays>()
        .and_then(|live| live.routes.get(key).cloned())
}

/// Builds the bounded `DisplaySessions` snapshot advertised to paired phones.
pub(crate) fn remote_snapshot(
    boot_id: String,
    cx: &App,
) -> sheprd_remote_control::control::displays::DisplaySessions {
    use sheprd_remote_control::control::displays::{
        DisplaySession, DisplaySessions, MAX_DISPLAY_SESSIONS,
    };

    let mut by_key: BTreeMap<(String, String), DisplaySession> = BTreeMap::new();
    for (rkey, displays) in discovery::snapshot_all(cx) {
        let host_label = route_for_key(&rkey, cx).map(|r| route_label(&r));
        let host_id = if rkey == "local" {
            None
        } else {
            Some(rkey.clone())
        };
        for d in displays {
            let id = make_session_id(&rkey, &d.id);
            by_key.insert(
                (rkey.clone(), d.id.clone()),
                DisplaySession {
                    id,
                    target: d.id.clone(),
                    kind: match d.kind {
                        DisplayKind::HostDisplay => "host_display".into(),
                        DisplayKind::AndroidDevice => "android_device".into(),
                    },
                    label: d.label.clone(),
                    state: d.state.clone(),
                    host: if rkey == "local" {
                        None
                    } else {
                        host_label.clone()
                    },
                    host_id: host_id.clone(),
                    model: d.model.clone(),
                    panes: Vec::new(),
                    action_seq: 0,
                    last_action: None,
                },
            );
        }
    }

    if let Some(live) = cx.try_global::<LiveDisplays>() {
        let now = Instant::now();
        for (pane_id, binding) in &live.panes {
            let rkey = route_key(&binding.route);
            let host_id = if rkey == "local" {
                None
            } else {
                Some(rkey.clone())
            };
            let entry = by_key
                .entry((rkey.clone(), binding.target.clone()))
                .or_insert_with(|| DisplaySession {
                    id: make_session_id(&rkey, &binding.target),
                    target: binding.target.clone(),
                    kind: match binding.descriptor.kind {
                        DisplayKind::HostDisplay => "host_display".into(),
                        DisplayKind::AndroidDevice => "android_device".into(),
                    },
                    label: binding.descriptor.label.clone(),
                    state: binding.descriptor.state.clone(),
                    host: if rkey == "local" {
                        None
                    } else {
                        Some(route_label(&binding.route))
                    },
                    host_id,
                    model: binding.descriptor.model.clone(),
                    panes: Vec::new(),
                    action_seq: 0,
                    last_action: None,
                });
            if entry.panes.len() < MAX_LINKS_PER_MACHINE && !entry.panes.contains(pane_id) {
                entry.panes.push(pane_id.clone());
            }
        }

        for (key, session) in &mut by_key {
            if let Some(action) = live.actions.get(key) {
                session.action_seq = action.seq;
                if now.saturating_duration_since(action.at) < Duration::from_secs(12) {
                    session.last_action = Some(action.label.clone());
                }
            }
        }
    }

    for session in by_key.values_mut() {
        session.panes.sort();
    }
    let displays = by_key.into_values().take(MAX_DISPLAY_SESSIONS).collect();
    DisplaySessions { boot_id, displays }
}

/// Stable URL-safe identifier combining host route and display target spec.
pub(crate) fn make_session_id(route_key: &str, target: &str) -> String {
    use sha2::{Digest as _, Sha256};
    let mut h = Sha256::new();
    h.update(route_key.as_bytes());
    h.update(b"\0");
    h.update(target.as_bytes());
    let d = h.finalize();
    format!(
        "dsp-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

#[derive(Deserialize)]
struct OneFrameReply {
    ok: bool,
    width: u32,
    height: u32,
    hash: String,
    #[serde(default)]
    jpeg: Option<String>,
}

/// Captures a scaled JPEG frame for `(route, target)`, serving directly from the
/// active `DisplayStreamHub` push stream when running (transcoding on host if
/// an Eco phone wants a smaller image), else falling back to `sheprd-acp display frame`.
pub(crate) fn capture(
    route: Route,
    target: String,
    width: u32,
    quality: u8,
    since: Option<String>,
    cx: &mut App,
) -> Task<Result<CapturedFrame, FrameFailure>> {
    let width = normalize_width(Some(width));
    let quality = normalize_quality(Some(quality));
    let rkey = route_key(&route);
    let cache_key = FrameCacheKey {
        route_key: rkey.clone(),
        target: target.clone(),
        width,
        quality,
    };

    if let Some(cached) = cx
        .try_global::<LiveDisplays>()
        .and_then(|live| live.cache.get(&cache_key))
        .filter(|c| c.captured_at.elapsed() <= CACHE_TTL)
    {
        let jpeg = if since.as_deref() == Some(cached.hash.as_str()) {
            None
        } else {
            Some(cached.jpeg.clone())
        };
        return Task::ready(Ok(CapturedFrame {
            hash: cached.hash.clone(),
            width: cached.width,
            height: cached.height,
            jpeg,
        }));
    }

    if let Some(streamed) = stream::touch_remote_frame(&route, &target, width, quality, cx) {
        if streamed.encoded_width <= width && streamed.encoded_quality <= quality {
            let jpeg = if since.as_deref() == Some(streamed.hash.as_str()) {
                None
            } else {
                Some(streamed.jpeg.clone())
            };
            return Task::ready(Ok(CapturedFrame {
                hash: streamed.hash.clone(),
                width: streamed.width,
                height: streamed.height,
                jpeg,
            }));
        }
        let derived_hash = format!("{}-{width}-{quality}", streamed.hash);
        if since.as_deref() == Some(derived_hash.as_str()) {
            return Task::ready(Ok(CapturedFrame {
                hash: derived_hash,
                width: streamed.width,
                height: streamed.height,
                jpeg: None,
            }));
        }
        let bg = cx.background_executor().clone();
        let transcoded = bg.spawn(async move {
            crate::machine::remote::frame::transcode_jpeg(
                &streamed.jpeg,
                (streamed.width, streamed.height),
                &streamed.hash,
                width,
                quality,
                since.as_deref(),
            )
            .map(|f| CapturedFrame {
                hash: f.hash,
                width: f.width,
                height: f.height,
                jpeg: f.jpeg.map(Arc::<[u8]>::from),
            })
            .map_err(|_| FrameFailure::Unavailable)
        });
        return cx.spawn(async move |cx: &mut AsyncApp| {
            let result = transcoded.await;
            if let Ok(ref captured) = result {
                cache_frame(cache_key, captured, cx);
            }
            result
        });
    }

    let Ok(parsed) = DisplayTargetSpec::parse(&target) else {
        return Task::ready(Err(FrameFailure::NotFound));
    };
    let bg = cx.background_executor().clone();
    let fetched = bg.spawn(async move { capture_one_shot(&route, &parsed, width, quality, since) });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = fetched.await;
        if let Ok(ref captured) = result {
            cache_frame(cache_key, captured, cx);
        }
        result
    })
}

/// Blocking single-frame capture via `sheprd-acp display frame` (used as fallback
/// when no push stream is active or by `sheprd display screenshot`).
pub(crate) fn capture_one_shot(
    route: &Route,
    target: &DisplayTargetSpec,
    width: u32,
    quality: u8,
    since: Option<String>,
) -> Result<CapturedFrame, FrameFailure> {
    let target_arg = target.as_arg();
    let output = match route {
        Route::Local => {
            let program = locate_local_acp().ok_or(FrameFailure::Unavailable)?;
            let mut cmd = sheprd_client::new_command(&program);
            cmd.args([
                "display",
                "frame",
                "--target",
                &target_arg,
                "--width",
                &width.to_string(),
                "--quality",
                &quality.to_string(),
            ]);
            if let Some(ref hash) = since {
                cmd.args(["--since", hash]);
            }
            cmd.stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .map_err(|_| FrameFailure::Unavailable)?
        }
        Route::Ssh(host) => {
            let mut args = format!(
                "display frame --target {} --width {} --quality {}",
                sheprd_client::shell_quote(&target_arg),
                width,
                quality
            );
            if let Some(ref hash) = since {
                args.push_str(" --since ");
                args.push_str(&sheprd_client::shell_quote(hash));
            }
            let script = crate::chat::remote_program_script(&args);
            let (mut cmd, _chan) = sheprd_client::shared_script_command_until(
                host,
                &script,
                sheprd_client::SshLane::Quick,
                Instant::now() + Duration::from_secs(12),
                || false,
            )
            .map_err(|_| FrameFailure::Unavailable)?;
            cmd.stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .map_err(|_| FrameFailure::Unavailable)?
        }
        Route::Remote(connect) => {
            let mut args = format!(
                "display frame --target {} --width {} --quality {}",
                sheprd_client::shell_quote(&target_arg),
                width,
                quality
            );
            if let Some(ref hash) = since {
                args.push_str(" --since ");
                args.push_str(&sheprd_client::shell_quote(hash));
            }
            let script = crate::chat::remote_program_script(&args);
            let stop = AtomicBool::new(false);
            let mut cmd = build_remote_command(connect, &script, &stop)
                .map_err(|_| FrameFailure::Unavailable)?;
            cmd.stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .map_err(|_| FrameFailure::Unavailable)?
        }
    };

    if !output.status.success() {
        return Err(FrameFailure::Unavailable);
    }
    let reply: OneFrameReply =
        serde_json::from_slice(&output.stdout).map_err(|_| FrameFailure::Unavailable)?;
    if !reply.ok || reply.width == 0 || reply.height == 0 {
        return Err(FrameFailure::Unavailable);
    }
    let jpeg = match reply.jpeg {
        Some(encoded) => {
            let raw = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| FrameFailure::Unavailable)?;
            if raw.is_empty()
                || raw.len() > MAX_FRAME_JPEG_BYTES
                || validate_jpeg_dimensions(&raw, (reply.width, reply.height)).is_none()
            {
                return Err(FrameFailure::Unavailable);
            }
            Some(Arc::<[u8]>::from(raw))
        }
        None => None,
    };
    Ok(CapturedFrame {
        hash: reply.hash,
        width: reply.width,
        height: reply.height,
        jpeg,
    })
}

fn cache_frame(key: FrameCacheKey, captured: &CapturedFrame, cx: &mut AsyncApp) {
    let Some(jpeg) = captured.jpeg.clone() else {
        return;
    };
    cx.update(|cx| {
        let live = cx.default_global::<LiveDisplays>();
        if live.cache.len() >= MAX_CACHED
            && !live.cache.contains_key(&key)
            && let Some(oldest) = live
                .cache
                .iter()
                .min_by_key(|(_, c)| c.captured_at)
                .map(|(k, _)| k.clone())
        {
            live.cache.remove(&oldest);
        }
        live.cache.insert(
            key,
            CachedFrame {
                hash: captured.hash.clone(),
                width: captured.width,
                height: captured.height,
                jpeg,
                captured_at: Instant::now(),
            },
        );
    });
}

pub(crate) fn to_remote_answer(result: Result<CapturedFrame, FrameFailure>) -> FrameAnswer {
    crate::machine::live::to_remote_answer(result)
}

#[allow(dead_code)]
fn _assert_action_kind_used(_: ActionKind) {}
