//! Turn-scoped file-lock coordination for `sheprd-acp` native chats.
//!
//! - Propagates `SHEPRD_LOCK_AUTO=1` (when `[locks] auto_hooks = true` is set
//!   in Sheprd's config) and `SHEPRD_BINARY` to child agent processes.
//! - Runs a single background worker thread that invokes
//!   `sheprd lock hook release-turn` whenever a chat transitions
//!   `Activity::Working -> Activity::Idle` or exits, providing belt-and-suspenders
//!   turn-end release alongside agent `Stop` hooks (covering interrupted or
//!   crashed turns).

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Condvar, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// Maximum wall-clock duration one `sheprd lock hook release-turn` invocation
/// may take before being terminated, so a hung control socket neither stalls
/// the session loop nor leaves a delayed release running into the next turn.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(2);
const RELEASE_POLL: Duration = Duration::from_millis(10);

/// Reads `[locks] auto_hooks` from Sheprd's local overrides or managed config
/// without depending on GPUI.
pub(crate) fn auto_hooks_enabled() -> bool {
    if let Ok(raw) = std::env::var("SHEPRD_LOCK_AUTO") {
        let lower = raw.trim().to_ascii_lowercase();
        if matches!(lower.as_str(), "0" | "false" | "off" | "no") {
            return false;
        }
        if matches!(lower.as_str(), "1" | "true" | "on" | "yes") {
            return true;
        }
    }
    let Ok(config_root) = sheprd_client::local_path::config_root() else {
        return false;
    };
    let local = config_root.join("herdr/config-gpui.local.toml");
    let managed = config_root.join("herdr/config-gpui.toml");
    parse_auto_hooks_from_files(&local, &managed)
}

pub(crate) fn parse_auto_hooks_from_files(local: &Path, managed: &Path) -> bool {
    for path in [local, managed] {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        if let Some(enabled) = parse_auto_hooks_toml(&text) {
            return enabled;
        }
    }
    false
}

/// Minimal, allocation-light parser for `[locks] auto_hooks = true|false`.
pub(crate) fn parse_auto_hooks_toml(text: &str) -> Option<bool> {
    let mut in_locks = false;
    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_locks = line[1..line.len() - 1].trim() == "locks";
            continue;
        }
        if in_locks
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "auto_hooks"
        {
            match value.trim() {
                "true" => return Some(true),
                "false" => return Some(false),
                _ => {}
            }
        }
    }
    None
}

/// Environment overrides to pass into spawned child agent processes so their
/// managed lock hooks can find Sheprd and know whether auto-locking is active.
pub(crate) fn child_env(sheprd: Option<&Path>) -> Vec<(&'static str, String)> {
    let mut env = Vec::new();
    if std::env::var_os("SHEPRD_LOCK_AUTO").is_none() && auto_hooks_enabled() {
        env.push(("SHEPRD_LOCK_AUTO", "1".to_owned()));
    }
    if std::env::var_os("SHEPRD_BINARY").is_none()
        && let Some(program) = sheprd.filter(|p| p.is_absolute()).and_then(Path::to_str)
    {
        env.push(("SHEPRD_BINARY", program.to_owned()));
    }
    env
}

fn in_sheprd_pane() -> bool {
    std::env::var("HERDR_PANE_ID").is_ok_and(|v| !v.is_empty())
        || std::env::var("HC_TERMINAL_ID").is_ok_and(|v| !v.is_empty())
}

#[derive(Default)]
struct Mailbox {
    requested: u64,
    completed: u64,
    closing: bool,
    exited: bool,
}

/// Handle cloned into the session callback to perform turn-end hook-lock
/// releases before the next turn can start.
#[derive(Clone)]
pub(crate) struct ReleaseHandle(Arc<(Mutex<Mailbox>, Condvar)>);

impl ReleaseHandle {
    /// Triggers a turn-end hook-lock release and waits until the worker
    /// completes (or kills a hung release at [`RELEASE_TIMEOUT`]) before
    /// returning. Because `Session` emits `Update::Activity(Activity::Idle)`
    /// synchronously before dispatching any queued prompt, waiting here ensures
    /// an old turn's release never races with the next turn's hook locks.
    pub(crate) fn release_turn(&self) {
        let (lock, wake) = &*self.0;
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closing || state.exited {
            return;
        }
        state.requested += 1;
        let target = state.requested;
        wake.notify_all();
        while state.completed < target && !state.exited {
            state = wake.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Dedicated worker that executes bounded turn-end lock releases so each turn's
/// release finishes strictly before the next turn starts without spawning
/// unbounded threads.
pub(crate) struct TurnLockReleaser {
    mailbox: Arc<(Mutex<Mailbox>, Condvar)>,
    worker: Option<thread::JoinHandle<()>>,
}

impl TurnLockReleaser {
    /// Starts the releaser when running inside a Herdr pane or herdr-core terminal.
    pub(crate) fn start(sheprd: Option<PathBuf>) -> Option<Self> {
        if !in_sheprd_pane() {
            return None;
        }
        let program: OsString = sheprd
            .map(PathBuf::into_os_string)
            .unwrap_or_else(|| OsString::from("sheprd"));
        Self::start_with(move || run_release_command(&program, RELEASE_TIMEOUT))
    }

    pub(crate) fn start_with(run_release: impl FnMut() + Send + 'static) -> Option<Self> {
        let mailbox = Arc::new((Mutex::new(Mailbox::default()), Condvar::new()));
        let shared = Arc::clone(&mailbox);
        let worker = thread::Builder::new()
            .name("acp-lock-release".to_owned())
            .spawn(move || run_worker(&shared, run_release))
            .ok()?;
        Some(Self {
            mailbox,
            worker: Some(worker),
        })
    }

    pub(crate) fn handle(&self) -> ReleaseHandle {
        ReleaseHandle(Arc::clone(&self.mailbox))
    }

    /// Triggers one final turn-end release (covering crashes/interrupts) and
    /// joins the worker thread.
    pub(crate) fn close(mut self) {
        let (lock, wake) = &*self.mailbox;
        {
            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
            state.requested += 1;
            state.closing = true;
        }
        wake.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run_release_command(program: &OsString, timeout: Duration) {
    let Ok(mut child) = sheprd_client::new_command(program)
        .args(["lock", "hook", "release-turn"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                thread::sleep(RELEASE_POLL);
            }
        }
    }
}

fn run_worker(mailbox: &(Mutex<Mailbox>, Condvar), mut run_release: impl FnMut()) {
    loop {
        let (target, should_release, closing) = {
            let (lock, wake) = mailbox;
            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
            while state.requested <= state.completed && !state.closing {
                state = wake.wait(state).unwrap_or_else(PoisonError::into_inner);
            }
            (
                state.requested,
                state.requested > state.completed,
                state.closing,
            )
        };
        if should_release {
            run_release();
            let (lock, wake) = mailbox;
            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
            state.completed = state.completed.max(target);
            wake.notify_all();
        }
        if closing {
            let (lock, wake) = mailbox;
            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
            state.exited = true;
            wake.notify_all();
            break;
        }
    }
}

#[cfg(test)]
mod tests;
