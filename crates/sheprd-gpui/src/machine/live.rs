//! Live VM session tracking and low-bandwidth adaptive frame capture shared
//! by the desktop ACP chat viewer and the remote control daemon for phones.
//!
//! Tracks which chat panes are using which local or borrowed virtual machines,
//! provides adaptive frame pacing (fast when changing or when an agent acts on
//! the VM, exponential backoff when idle, plus an ultra-low-bandwidth Slow/Eco
//! mode), and caches captured frames briefly so concurrent desktop + mobile
//! viewers share one guest capture.

use crate::{
    browser::{Location, Store},
    control::protocol::{
        lend::{LendAnswer, LendCall, LendRequest, MAX_FRAME_WIDTH, MIN_FRAME_WIDTH},
        tabs::{MachineButton, MachineModifier, TabOp},
    },
    machine::remote::{frame::Frame, link},
    teleport::Host,
};
use base64::Engine as _;
use gpui::{App, AsyncApp, Global, Task};
use sheprd_chat_protocol::{EntryKind, ToolKind, Transcript};
use sheprd_remote_control::control::machines::{
    FrameAnswer, FrameFailure, MAX_ACTION_CHARS, MAX_FRAME_JPEG_BYTES, MAX_LINKS_PER_MACHINE,
    MAX_MACHINES, MachineSession, MachineSessions, normalize_quality, normalize_width,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

/// How long an unclaimed pane->machine binding stays associated with a chat
/// while the VM keeps running.
const BINDING_TTL: Duration = Duration::from_secs(30 * 60);
/// Short TTL for sharing one captured frame across desktop + mobile viewers.
const CACHE_TTL: Duration = Duration::from_millis(200);
/// Maximum cached frames across all VMs and size buckets.
const MAX_CACHED: usize = 16;
/// Maximum pane bindings kept in memory.
const MAX_BINDINGS: usize = 128;

/// Live cadence bounds (ms): fast when active, exponential backoff when idle.
const LIVE_FAST_MS: u64 = 450;
const LIVE_MAX_IDLE_MS: u64 = 3_000;
/// Slow ("Eco") cadence bounds (ms): minimal CPU and bandwidth.
const SLOW_FAST_MS: u64 = 2_500;
const SLOW_MAX_IDLE_MS: u64 = 5_000;
/// RTT threshold above which requested frame width shrinks to keep latency low.
const SLOW_RTT: Duration = Duration::from_millis(550);
/// RTT threshold below which requested frame width can grow back.
const QUICK_RTT: Duration = Duration::from_millis(160);

/// Streaming cadence chosen by the viewer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum StreamMode {
    /// Fast adaptive updates (~2 fps when changing, backs off to 3s when idle).
    #[default]
    Live,
    /// Low-bandwidth periodic updates (2.5s active, 5s idle, 480px q=45).
    Slow,
    /// No frames fetched.
    Paused,
}

impl StreamMode {
    pub(crate) fn toggle_speed(self) -> Self {
        match self {
            Self::Live => Self::Slow,
            Self::Slow | Self::Paused => Self::Live,
        }
    }

    pub(crate) fn toggle_pause(self, resume_to: Self) -> Self {
        match self {
            Self::Paused => match resume_to {
                Self::Paused => Self::Live,
                other => other,
            },
            Self::Live | Self::Slow => Self::Paused,
        }
    }
}

/// Adaptive pacing and resolution controller for one live VM viewer.
#[derive(Clone, Debug)]
pub(crate) struct Cadence {
    pub(crate) mode: StreamMode,
    /// Last non-paused mode to restore when resuming.
    pub(crate) resume_mode: StreamMode,
    pub(crate) unchanged_streak: u32,
    pub(crate) width: u32,
    pub(crate) last_activity_seq: u64,
}

impl Default for Cadence {
    fn default() -> Self {
        Self {
            mode: StreamMode::Live,
            resume_mode: StreamMode::Live,
            unchanged_streak: 0,
            width: 640,
            last_activity_seq: 0,
        }
    }
}

impl Cadence {
    pub(crate) fn set_mode(&mut self, mode: StreamMode) {
        if mode != StreamMode::Paused {
            self.resume_mode = mode;
        }
        self.mode = mode;
        self.unchanged_streak = 0;
    }

    /// Target `(width, quality)` for the next frame request, adapted to mode,
    /// expanded height (`tall`), and recent capture RTT.
    pub(crate) fn params(&self, tall: bool) -> (u32, u8) {
        match self.mode {
            StreamMode::Slow => (self.width.min(480).max(256), 45),
            StreamMode::Live | StreamMode::Paused => {
                let cap = if tall { 960 } else { 640 };
                let quality = if tall { 65 } else { 55 };
                (self.width.min(cap).max(256), quality)
            }
        }
    }

    /// Records a completed frame fetch and returns the delay before the next one.
    pub(crate) fn on_frame(
        &mut self,
        changed: bool,
        took: Duration,
        activity_seq: u64,
        tall: bool,
    ) -> Duration {
        let activity_bumped = activity_seq != self.last_activity_seq;
        self.last_activity_seq = activity_seq;
        let max_width = match self.mode {
            StreamMode::Slow => 480,
            StreamMode::Live | StreamMode::Paused => {
                if tall {
                    960
                } else {
                    640
                }
            }
        };
        if took > SLOW_RTT {
            self.width = (self.width * 3 / 4).clamp(256, max_width);
        } else if took < QUICK_RTT {
            self.width = (self.width + 64).clamp(256, max_width);
        }
        if changed || activity_bumped {
            self.unchanged_streak = 0;
        } else {
            self.unchanged_streak = self.unchanged_streak.saturating_add(1);
        }
        self.next_delay()
    }

    /// Delay before the next capture based on current mode and idle streak.
    pub(crate) fn next_delay(&self) -> Duration {
        let (base, max) = match self.mode {
            StreamMode::Live => (LIVE_FAST_MS, LIVE_MAX_IDLE_MS),
            StreamMode::Slow => (SLOW_FAST_MS, SLOW_MAX_IDLE_MS),
            StreamMode::Paused => return Duration::from_secs(60),
        };
        let shift = self.unchanged_streak.min(4);
        let ms = base.saturating_mul(1u64 << shift).min(max);
        Duration::from_millis(ms)
    }
}

/// Resolved VM associated with a chat pane.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BoundMachine {
    pub(crate) name: String,
    pub(crate) os: String,
    pub(crate) state: String,
    /// `(endpoint_id, label)` when borrowed from another Mac; `None` when local.
    pub(crate) remote: Option<(String, String)>,
    pub(crate) claimed: bool,
}

#[derive(Clone, Debug)]
struct PaneBinding {
    name: String,
    remote: Option<(String, String)>,
    claimed: bool,
    updated_at: Instant,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct FrameCacheKey {
    name: String,
    remote_endpoint: Option<String>,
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

/// Captured frame ready for desktop painting or forwarding to phones.
#[derive(Clone, Debug)]
pub(crate) struct CapturedFrame {
    pub(crate) hash: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// `None` when unchanged since the requested `since` hash.
    pub(crate) jpeg: Option<Arc<[u8]>>,
}

/// Kind of agent interaction recorded on a VM, used for live Muse-style overlays.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ActionKind {
    Click { x: u32, y: u32, count: u8 },
    Type,
    Key,
    Exec,
    Screenshot,
}

/// Most recent agent interaction on a VM.
#[derive(Clone, Debug)]
pub(crate) struct MachineAction {
    pub(crate) seq: u64,
    pub(crate) kind: ActionKind,
    pub(crate) label: String,
    pub(crate) at: Instant,
}

/// App-wide live VM binding registry and short-TTL frame cache.
#[derive(Default)]
pub(crate) struct LiveMachines {
    panes: HashMap<String, PaneBinding>,
    activity: HashMap<String, u64>,
    actions: HashMap<String, MachineAction>,
    cache: HashMap<FrameCacheKey, CachedFrame>,
    version: u64,
}

impl Global for LiveMachines {}

impl LiveMachines {
    fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    fn prune(&mut self, now: Instant) {
        self.panes.retain(|_, binding| {
            binding.claimed || now.saturating_duration_since(binding.updated_at) < BINDING_TTL
        });
        self.cache
            .retain(|_, cached| now.saturating_duration_since(cached.captured_at) <= CACHE_TTL * 4);
    }
}

/// Records that `pane` used or claimed VM `name` (locally or on `remote`).
pub(crate) fn note_pane_use(
    pane: Option<String>,
    name: String,
    remote: Option<(String, String)>,
    claimed: bool,
    cx: &mut App,
) {
    let now = Instant::now();
    let live = cx.default_global::<LiveMachines>();
    live.prune(now);
    *live.activity.entry(name.clone()).or_default() += 1;
    if let Some(pane) = pane.filter(|p| !p.is_empty()) {
        if live.panes.len() >= MAX_BINDINGS && !live.panes.contains_key(&pane) {
            if let Some(oldest) = live
                .panes
                .iter()
                .min_by_key(|(_, b)| b.updated_at)
                .map(|(k, _)| k.clone())
            {
                live.panes.remove(&oldest);
            }
        }
        let was_claimed = live
            .panes
            .get(&pane)
            .is_some_and(|b| b.name == name && b.remote == remote && b.claimed);
        live.panes.insert(
            pane,
            PaneBinding {
                name,
                remote,
                claimed: claimed || was_claimed,
                updated_at: now,
            },
        );
    }
    live.bump_version();
}

/// Records an agent interaction (`click`, `type`, `key`, `exec`, `screenshot`)
/// on VM `name` so desktop chats auto-surface with live overlays and phones in
/// "On action" mode capture a fresh frame immediately.
pub(crate) fn note_action(
    pane: Option<String>,
    name: String,
    remote: Option<(String, String)>,
    kind: ActionKind,
    label: String,
    cx: &mut App,
) {
    note_pane_use(pane, name.clone(), remote, false, cx);
    let sanitized = sanitize_action_label(&label);
    let live = cx.default_global::<LiveMachines>();
    let seq = live.activity.get(&name).copied().unwrap_or(1);
    live.actions.insert(
        name,
        MachineAction {
            seq,
            kind,
            label: sanitized,
            at: Instant::now(),
        },
    );
    live.bump_version();
    cx.refresh_windows();
}

/// Summarizes an interactive VM `TabOp` into an `ActionKind` and a concise,
/// privacy-safe label for live overlays (never exposing typed text or command
/// arguments).
pub(crate) fn describe_tab_op(op: &TabOp) -> Option<(ActionKind, String)> {
    match op {
        TabOp::MachineClick {
            x,
            y,
            button,
            count,
            ..
        } => {
            let verb = match (button, *count) {
                (MachineButton::Right, _) => "Right-clicking",
                (MachineButton::Left, 2) => "Double-clicking",
                (MachineButton::Left, 3) => "Triple-clicking",
                (MachineButton::Left, _) => "Clicking",
            };
            Some((
                ActionKind::Click {
                    x: *x,
                    y: *y,
                    count: *count,
                },
                format!("{verb} ({x}, {y})"),
            ))
        }
        TabOp::MachineType { text, .. } => {
            let n = text.chars().count();
            Some((ActionKind::Type, format!("Typing {n} chars")))
        }
        TabOp::MachineKey { key, modifiers, .. } => {
            let mut combo = String::new();
            for m in modifiers {
                combo.push_str(match m {
                    MachineModifier::Cmd => "⌘",
                    MachineModifier::Control => "⌃",
                    MachineModifier::Option => "⌥",
                    MachineModifier::Shift => "⇧",
                    MachineModifier::Fn => "fn+",
                });
            }
            combo.push_str(key);
            Some((ActionKind::Key, format!("Pressing {combo}")))
        }
        TabOp::MachineExec { command, .. } => {
            let bin = command
                .first()
                .and_then(|s| s.rsplit('/').next())
                .filter(|s| !s.is_empty())
                .unwrap_or("command");
            Some((ActionKind::Exec, format!("Running {bin}")))
        }
        TabOp::MachineScreenshot { .. } => {
            Some((ActionKind::Screenshot, "Taking screenshot".into()))
        }
        _ => None,
    }
}

/// Returns the most recent agent interaction on VM `name`, if any.
pub(crate) fn last_action(name: &str, cx: &App) -> Option<MachineAction> {
    cx.try_global::<LiveMachines>()
        .and_then(|live| live.actions.get(name).cloned())
}

fn sanitize_action_label(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_ACTION_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Working".into()
    } else {
        trimmed.to_owned()
    }
}

/// Records that `pane` released its claim on VM `name`.
pub(crate) fn note_pane_release(pane: Option<String>, name: &str, cx: &mut App) {
    let live = cx.default_global::<LiveMachines>();
    *live.activity.entry(name.to_owned()).or_default() += 1;
    if let Some(pane) = pane
        && let Some(binding) = live.panes.get_mut(&pane)
        && binding.name == name
    {
        binding.claimed = false;
        binding.updated_at = Instant::now();
    }
    live.bump_version();
}

/// Current activity sequence number for VM `name`.
pub(crate) fn activity_seq(name: &str, cx: &App) -> u64 {
    cx.try_global::<LiveMachines>()
        .and_then(|live| live.activity.get(name).copied())
        .unwrap_or(0)
}

/// Monotonic version of the pane->machine binding table.
pub(crate) fn registry_version(cx: &App) -> u64 {
    cx.try_global::<LiveMachines>()
        .map_or(0, |live| live.version)
}

/// Resolves the active VM for a chat pane, checking:
/// 1. Direct pane binding (from `sheprd machine` commands / claims).
/// 2. Open VM tab in the chat's workspace.
/// 3. Recent `sheprd machine` tool call in the chat transcript matching a running VM.
pub(crate) fn for_chat(
    pane_id: &str,
    workspace_id: Option<&str>,
    transcript: &Transcript,
    cx: &App,
) -> Option<BoundMachine> {
    if let Some(binding) = cx
        .try_global::<LiveMachines>()
        .and_then(|live| live.panes.get(pane_id))
    {
        let (os, state) = machine_os_and_state(&binding.name, binding.remote.is_some());
        if binding.claimed || matches!(state.as_str(), "running" | "starting") {
            return Some(BoundMachine {
                name: binding.name.clone(),
                os,
                state,
                remote: binding.remote.clone(),
                claimed: binding.claimed,
            });
        }
    }

    if let Some(workspace_id) = workspace_id
        && let Some(store) = cx.try_global::<Store>()
    {
        for tab in store.tabs() {
            if tab.workspace_id != workspace_id {
                continue;
            }
            match tab.location.as_ref() {
                Some(Location::Machine { name }) => {
                    let (os, state) = machine_os_and_state(name.as_str(), false);
                    if matches!(state.as_str(), "running" | "starting") {
                        return Some(BoundMachine {
                            name: name.to_string(),
                            os,
                            state,
                            remote: None,
                            claimed: false,
                        });
                    }
                }
                Some(Location::RemoteMachine { endpoint, name }) => {
                    return Some(BoundMachine {
                        name: name.to_string(),
                        os: "macos".into(),
                        state: "running".into(),
                        remote: Some((endpoint.clone(), endpoint.clone())),
                        claimed: false,
                    });
                }
                _ => {}
            }
        }
    }

    if let Some(name) = mentioned_running_machine(transcript) {
        let (os, state) = machine_os_and_state(&name, false);
        return Some(BoundMachine {
            name,
            os,
            state,
            remote: None,
            claimed: false,
        });
    }

    None
}

/// Builds the bounded `MachineSessions` snapshot advertised to paired phones.
pub(crate) fn remote_snapshot(boot_id: String, cx: &App) -> MachineSessions {
    let mut by_key: BTreeMap<(String, Option<String>), MachineSession> = BTreeMap::new();

    #[cfg(target_os = "macos")]
    for name in crate::machine::running() {
        let (os, state) = machine_os_and_state(name.as_str(), false);
        by_key.insert(
            (name.to_string(), None),
            MachineSession {
                name: name.to_string(),
                os,
                state,
                host: None,
                panes: Vec::new(),
                workspaces: Vec::new(),
                action_seq: 0,
                last_action: None,
            },
        );
    }

    if let Some(live) = cx.try_global::<LiveMachines>() {
        let now = Instant::now();
        for (pane_id, binding) in &live.panes {
            if !binding.claimed && now.saturating_duration_since(binding.updated_at) >= BINDING_TTL
            {
                continue;
            }
            let host = binding.remote.as_ref().map(|(_, label)| label.clone());
            let (os, state) = machine_os_and_state(&binding.name, binding.remote.is_some());
            if !binding.claimed && !matches!(state.as_str(), "running" | "starting") {
                continue;
            }
            let entry = by_key
                .entry((binding.name.clone(), host.clone()))
                .or_insert_with(|| MachineSession {
                    name: binding.name.clone(),
                    os,
                    state,
                    host,
                    panes: Vec::new(),
                    workspaces: Vec::new(),
                    action_seq: 0,
                    last_action: None,
                });
            if entry.panes.len() < MAX_LINKS_PER_MACHINE && !entry.panes.contains(pane_id) {
                entry.panes.push(pane_id.clone());
            }
        }
    }

    if let Some(store) = cx.try_global::<Store>() {
        for tab in store.tabs() {
            match tab.location.as_ref() {
                Some(Location::Machine { name }) => {
                    if let Some(entry) = by_key.get_mut(&(name.to_string(), None))
                        && entry.workspaces.len() < MAX_LINKS_PER_MACHINE
                        && !entry.workspaces.contains(&tab.workspace_id)
                    {
                        entry.workspaces.push(tab.workspace_id.clone());
                    }
                }
                Some(Location::RemoteMachine { endpoint, name }) => {
                    let entry = by_key
                        .entry((name.to_string(), Some(endpoint.clone())))
                        .or_insert_with(|| MachineSession {
                            name: name.to_string(),
                            os: "macos".into(),
                            state: "running".into(),
                            host: Some(endpoint.clone()),
                            panes: Vec::new(),
                            workspaces: Vec::new(),
                            action_seq: 0,
                            last_action: None,
                        });
                    if entry.workspaces.len() < MAX_LINKS_PER_MACHINE
                        && !entry.workspaces.contains(&tab.workspace_id)
                    {
                        entry.workspaces.push(tab.workspace_id.clone());
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(live) = cx.try_global::<LiveMachines>() {
        let now = Instant::now();
        for session in by_key.values_mut() {
            if let Some(action) = live.actions.get(&session.name) {
                session.action_seq = action.seq;
                if now.saturating_duration_since(action.at) < Duration::from_secs(12) {
                    session.last_action = Some(action.label.clone());
                }
            } else if let Some(&seq) = live.activity.get(&session.name) {
                session.action_seq = seq;
            }
        }
    }

    for session in by_key.values_mut() {
        session.panes.sort();
        session.workspaces.sort();
    }
    let machines: Vec<MachineSession> = by_key.into_values().take(MAX_MACHINES).collect();
    MachineSessions { boot_id, machines }
}

/// Looks up the remote host `(endpoint_id, label)` for `name` if it is a
/// borrowed VM rather than a local one.
pub(crate) fn remote_host_for(name: &str, cx: &App) -> Option<(String, String)> {
    if let Some(live) = cx.try_global::<LiveMachines>()
        && let Some(remote) = live
            .panes
            .values()
            .find(|b| b.name == name)
            .and_then(|b| b.remote.clone())
    {
        return Some(remote);
    }
    if let Some(store) = cx.try_global::<Store>() {
        for tab in store.tabs() {
            if let Some(Location::RemoteMachine {
                endpoint,
                name: tab_name,
            }) = tab.location.as_ref()
                && tab_name.as_str() == name
            {
                return Some((endpoint.clone(), endpoint.clone()));
            }
        }
    }
    None
}

/// Captures a scaled JPEG frame for a local or borrowed VM, checking the short
/// host-side cache first so concurrent desktop + mobile viewers share one capture.
pub(crate) fn capture(
    name: String,
    remote: Option<(Host, String, String)>,
    width: u32,
    quality: u8,
    since: Option<String>,
    cx: &mut App,
) -> Task<Result<CapturedFrame, FrameFailure>> {
    let width = normalize_width(Some(width));
    let quality = normalize_quality(Some(quality));
    let cache_key = FrameCacheKey {
        name: name.clone(),
        remote_endpoint: remote.as_ref().map(|(_, endpoint, _)| endpoint.clone()),
        width,
        quality,
    };
    if let Some(cached) = cx
        .try_global::<LiveMachines>()
        .and_then(|live| live.cache.get(&cache_key))
        .filter(|cached| cached.captured_at.elapsed() <= CACHE_TTL)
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

    if let Some((host, _endpoint, label)) = remote {
        let request = LendRequest::Frame {
            name: name.clone(),
            width: width.clamp(MIN_FRAME_WIDTH, MAX_FRAME_WIDTH),
            since,
        };
        let background = cx.background_executor().clone();
        let fetched = background.spawn(async move {
            let call = LendCall {
                borrower: link::BORROWER.clone(),
                owner: "live session viewer".to_owned(),
                request,
            };
            match link::run(
                &host,
                &label,
                &call,
                Duration::from_secs(15),
                &Default::default(),
            ) {
                Ok(LendAnswer::Frame {
                    hash,
                    width,
                    height,
                    jpeg,
                }) => {
                    let bytes = match jpeg {
                        Some(encoded) => {
                            let raw = base64::engine::general_purpose::STANDARD
                                .decode(encoded)
                                .map_err(|_| FrameFailure::Unavailable)?;
                            if raw.is_empty() || raw.len() > MAX_FRAME_JPEG_BYTES {
                                return Err(FrameFailure::Unavailable);
                            }
                            Some(Arc::<[u8]>::from(raw))
                        }
                        None => None,
                    };
                    Ok(CapturedFrame {
                        hash,
                        width,
                        height,
                        jpeg: bytes,
                    })
                }
                Ok(_) | Err(_) => Err(FrameFailure::Unavailable),
            }
        });
        return cx.spawn(async move |cx: &mut AsyncApp| {
            let result = fetched.await;
            if let Ok(ref captured) = result {
                cache_frame(cache_key, captured, cx);
            }
            result
        });
    }

    #[cfg(target_os = "macos")]
    {
        let Ok(parsed_name) = crate::machine::Name::try_from(name.clone()) else {
            return Task::ready(Err(FrameFailure::NotFound));
        };
        if crate::machine::status(&parsed_name) != crate::machine::Status::Running {
            return Task::ready(Err(FrameFailure::NotRunning));
        }
        // Serve directly from the persistent guest push stream when active
        // (zero extra guest capture, <1ms latency, 0 bytes on 304 match).
        if let Some(streamed) = super::stream::touch_remote_frame(&name, width, quality, cx) {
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
        let task = crate::machine::agent::frame(&parsed_name, width, quality, since, cx);
        cx.spawn(async move |cx: &mut AsyncApp| {
            let result = match task.await {
                Ok(Frame {
                    hash,
                    width,
                    height,
                    jpeg,
                }) => {
                    let jpeg = jpeg.map(Arc::<[u8]>::from);
                    Ok(CapturedFrame {
                        hash,
                        width,
                        height,
                        jpeg,
                    })
                }
                Err(crate::machine::agent::Error::NotRunning(_)) => Err(FrameFailure::NotRunning),
                Err(crate::machine::agent::Error::Refused {
                    refusal: crate::machine::agent::Refusal::NotReady,
                    ..
                }) => Err(FrameFailure::NotReady),
                Err(crate::machine::agent::Error::Refused {
                    refusal: crate::machine::agent::Refusal::Unsupported,
                    ..
                }) => Err(FrameFailure::Unsupported),
                Err(_) => Err(FrameFailure::Unavailable),
            };
            if let Ok(ref captured) = result {
                cache_frame(cache_key, captured, cx);
            }
            result
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (cache_key, since);
        Task::ready(Err(FrameFailure::Unsupported))
    }
}

/// Converts a captured frame result into the remote control `FrameAnswer`.
pub(crate) fn to_remote_answer(result: Result<CapturedFrame, FrameFailure>) -> FrameAnswer {
    match result {
        Ok(captured) => FrameAnswer::Frame {
            hash: captured.hash,
            width: captured.width,
            height: captured.height,
            jpeg: captured
                .jpeg
                .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)),
        },
        Err(failure) => FrameAnswer::Failed { failure },
    }
}

fn cache_frame(key: FrameCacheKey, captured: &CapturedFrame, cx: &mut AsyncApp) {
    let Some(jpeg) = captured.jpeg.clone() else {
        return;
    };
    let hash = captured.hash.clone();
    let (width, height) = (captured.width, captured.height);
    cx.update(|cx| {
        let live = cx.default_global::<LiveMachines>();
        if live.cache.len() >= MAX_CACHED
            && !live.cache.contains_key(&key)
            && let Some(oldest) = live
                .cache
                .iter()
                .min_by_key(|(_, entry)| entry.captured_at)
                .map(|(k, _)| k.clone())
        {
            live.cache.remove(&oldest);
        }
        live.cache.insert(
            key,
            CachedFrame {
                hash,
                width,
                height,
                jpeg,
                captured_at: Instant::now(),
            },
        );
    });
}

fn machine_os_and_state(name: &str, remote: bool) -> (String, String) {
    if remote {
        return ("macos".into(), "running".into());
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(parsed) = crate::machine::Name::try_from(name.to_owned()) {
            let state = match crate::machine::status(&parsed) {
                crate::machine::Status::Running => "running",
                crate::machine::Status::Starting => "starting",
                crate::machine::Status::Saving => "saving",
                crate::machine::Status::Stopped => "stopped",
                crate::machine::Status::Failed(_) => "failed",
            };
            let os = crate::machine::guest_os(&parsed)
                .map(|os| os.name().to_owned())
                .unwrap_or_else(|| "macos".into());
            return (os, state.into());
        }
    }
    let _ = name;
    ("macos".into(), "stopped".into())
}

/// Scans the most recent tool calls in `transcript` for a `sheprd machine`
/// invocation targeting a currently running local VM.
fn mentioned_running_machine(transcript: &Transcript) -> Option<String> {
    #[cfg(target_os = "macos")]
    let running: BTreeSet<String> = crate::machine::running()
        .into_iter()
        .map(|name| name.to_string())
        .collect();
    #[cfg(not(target_os = "macos"))]
    let running: BTreeSet<String> = BTreeSet::new();

    if running.is_empty() {
        return None;
    }
    for entry in transcript.entries.iter().rev().take(64) {
        let EntryKind::Tool(tool) = &entry.kind else {
            continue;
        };
        if tool.kind != ToolKind::Execute {
            continue;
        }
        if let Some(name) = extract_machine_from_command(&tool.title, &running) {
            return Some(name);
        }
    }
    None
}

/// Extracts a running VM name from a shell command string like
/// `sheprd machine exec linux-dev -- ls` or `sheprd machine claim my-mac`.
pub(crate) fn extract_machine_from_command(
    command: &str,
    running: &BTreeSet<String>,
) -> Option<String> {
    let tokens: Vec<&str> = command.split_whitespace().collect();
    for window in tokens.windows(2) {
        let is_sheprd = window[0] == "sheprd" || window[0].ends_with("/sheprd");
        if is_sheprd && window[1] == "machine" {
            for token in tokens.iter().skip(2) {
                let cleaned = token.trim_matches(|c| c == '"' || c == '\'');
                if running.contains(cleaned) {
                    return Some(cleaned.to_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadence_backs_off_when_idle_and_snaps_back_on_change_or_activity() {
        let mut cadence = Cadence::default();
        assert_eq!(cadence.next_delay(), Duration::from_millis(LIVE_FAST_MS));

        let d1 = cadence.on_frame(false, Duration::from_millis(80), 0, false);
        assert_eq!(d1, Duration::from_millis(LIVE_FAST_MS * 2));
        let d2 = cadence.on_frame(false, Duration::from_millis(80), 0, false);
        assert_eq!(d2, Duration::from_millis(LIVE_FAST_MS * 4));
        let d3 = cadence.on_frame(false, Duration::from_millis(80), 0, false);
        assert_eq!(d3, Duration::from_millis(LIVE_MAX_IDLE_MS));

        // Agent activity immediately resets backoff.
        let d4 = cadence.on_frame(false, Duration::from_millis(80), 1, false);
        assert_eq!(d4, Duration::from_millis(LIVE_FAST_MS));

        // Slow mode uses longer intervals and lower width/quality.
        cadence.set_mode(StreamMode::Slow);
        assert_eq!(cadence.params(true), (480, 45));
        assert_eq!(cadence.next_delay(), Duration::from_millis(SLOW_FAST_MS));
    }

    #[test]
    fn extracts_running_machine_name_from_shell_command() {
        let running: BTreeSet<String> = ["linux-dev".into(), "mac-1".into()].into_iter().collect();
        assert_eq!(
            extract_machine_from_command("sheprd machine exec linux-dev -- uname -a", &running),
            Some("linux-dev".into())
        );
        assert_eq!(
            extract_machine_from_command(
                "/usr/local/bin/sheprd machine screenshot mac-1 /tmp/a.png",
                &running
            ),
            Some("mac-1".into())
        );
        assert_eq!(
            extract_machine_from_command("cargo test --workspace", &running),
            None
        );
    }
}
