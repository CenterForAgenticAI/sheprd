//! Self-health watcher for `sheprd-remote-control serve`: runs on its own OS
//! thread outside the Tokio runtime so a stalled runtime, dead HTTPS accept
//! loop, or unresponsive/missing control endpoint is caught even when Sheprd
//! is closed or the daemon runs on a headless host. After sustained failures
//! it triggers a non-zero exit so launchd, systemd, or Task Scheduler starts a
//! fresh daemon.

mod error;
pub use error::Error;

use crate::control::{self, Request, Response};
use std::{
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};
use tokio::{runtime::Handle, sync::watch};

/// How often the daemon checks its own health.
const CHECK_INTERVAL: Duration = Duration::from_secs(15);
/// How long an async runtime ping may take before counting as stalled.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Consecutive failed checks before exiting: long enough (~45s+) that sleep
/// or transient load spikes never cause false restarts.
pub(super) const FAILURES_BEFORE_EXIT: u32 = 3;
/// How long the watchdog waits for graceful shutdown and Tokio runtime teardown
/// to finish before forcing a non-zero exit (must exceed `SHUTDOWN_GRACE` plus
/// `RUNTIME_SHUTDOWN_TIMEOUT` in `main.rs`).
const EXIT_GRACE: Duration = Duration::from_secs(6);

/// Keeps the watchdog running until dropped. Dropping it wakes the thread
/// during a normal shutdown so it exits promptly, while leaving any already-armed
/// forced-exit timer running after a health failure until the process exits.
pub(super) struct Guard {
    _shutdown: mpsc::SyncSender<()>,
    unhealthy: Arc<Mutex<Option<Error>>>,
}

impl Guard {
    /// The health check that triggered shutdown, if the watchdog ended this
    /// run rather than a requested shutdown.
    pub(super) fn failure(&self) -> Option<Error> {
        *self
            .unhealthy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Starts the daemon's self-health watcher on an independent OS thread.
pub(super) fn start(
    state_dir: &Path,
    runtime: Handle,
    https_alive: Arc<AtomicBool>,
    control_alive: Arc<AtomicBool>,
    released: Arc<AtomicBool>,
    stop: watch::Sender<bool>,
    stopped: watch::Receiver<bool>,
) -> std::io::Result<Guard> {
    let (shutdown_tx, shutdown_rx) = mpsc::sync_channel::<()>(1);
    let unhealthy: Arc<Mutex<Option<Error>>> = Arc::new(Mutex::new(None));
    let unhealthy_thread = Arc::clone(&unhealthy);
    let state_dir = state_dir.to_owned();
    let control_address = control::address(&state_dir);
    thread::Builder::new()
        .name("herdr-remote-watchdog".into())
        .spawn(move || {
            let probe = || {
                check_health(
                    &https_alive,
                    &control_alive,
                    &runtime,
                    &control_address,
                    PROBE_TIMEOUT,
                )
            };
            watch_loop(
                FAILURES_BEFORE_EXIT,
                || wait_or_shutdown(&shutdown_rx, CHECK_INTERVAL),
                || *stopped.borrow(),
                probe,
                |failure| {
                    *unhealthy_thread
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = Some(failure);
                    stop.send_replace(true);
                    // Keep the forced exit armed past `drop(Guard)` through
                    // Tokio runtime shutdown: if the process exits cleanly
                    // before `EXIT_GRACE`, the OS ends this thread with it;
                    // otherwise a stuck worker or blocking task cannot prevent
                    // the service manager from restarting the daemon.
                    thread::sleep(EXIT_GRACE);
                    tracing::error!(
                        %failure,
                        "Remote control daemon did not exit in time after self-check failure; forcing exit"
                    );
                    if !released.swap(true, Ordering::AcqRel) {
                        control::release(&state_dir);
                    }
                    std::process::exit(1);
                },
            );
        })?;
    Ok(Guard {
        _shutdown: shutdown_tx,
        unhealthy,
    })
}

/// Waits up to `duration` for shutdown; returns `true` when the wait elapsed
/// normally and `false` when shutdown was signalled.
fn wait_or_shutdown(shutdown: &mpsc::Receiver<()>, duration: Duration) -> bool {
    matches!(
        shutdown.recv_timeout(duration),
        Err(RecvTimeoutError::Timeout)
    )
}

/// Checks the HTTPS listener, control listener thread, Tokio runtime, and
/// control endpoint responsiveness (using side-effect-free `Request::PushStatus`
/// so Sheprd's open-app tracking is never disturbed).
pub(super) fn check_health(
    https_alive: &AtomicBool,
    control_alive: &AtomicBool,
    runtime: &Handle,
    control_address: &Path,
    runtime_timeout: Duration,
) -> Result<(), Error> {
    if !https_alive.load(Ordering::Acquire) {
        return Err(Error::HttpsListener);
    }
    if !control_alive.load(Ordering::Acquire) {
        return Err(Error::Control);
    }
    if !ping_runtime(runtime, runtime_timeout) {
        return Err(Error::Runtime);
    }
    match control::request(control_address, &Request::PushStatus) {
        Ok(Response::PushStatus(_)) => Ok(()),
        _ => Err(Error::Control),
    }
}

/// Schedules a trivial task on `runtime` and waits up to `timeout` for it to
/// run, detecting runtime starvation or deadlock.
fn ping_runtime(runtime: &Handle, timeout: Duration) -> bool {
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    runtime.spawn(async move {
        let _ = tx.send(());
    });
    rx.recv_timeout(timeout).is_ok()
}

/// Core watchdog loop, pure over its wait, stop-check, probe, and unhealthy
/// action so unit tests verify every transition without real sleeps or exits.
pub(super) fn watch_loop(
    threshold: u32,
    mut wait: impl FnMut() -> bool,
    mut is_stopped: impl FnMut() -> bool,
    mut probe: impl FnMut() -> Result<(), Error>,
    on_unhealthy: impl FnOnce(Error),
) {
    let threshold = threshold.max(1);
    let mut failures: u32 = 0;
    while wait() {
        if is_stopped() {
            return;
        }
        match probe() {
            Ok(()) => {
                if failures > 0 {
                    tracing::info!(failures, "Remote control daemon self-check recovered");
                    failures = 0;
                }
            }
            Err(failure) => {
                if is_stopped() {
                    return;
                }
                failures = failures.saturating_add(1);
                tracing::warn!(
                    %failure,
                    failures,
                    limit = threshold,
                    "Remote control daemon self-check failed"
                );
                if failures >= threshold {
                    tracing::error!(
                        %failure,
                        failures,
                        "Remote control daemon unhealthy; exiting for service manager restart"
                    );
                    on_unhealthy(failure);
                    return;
                }
            }
        }
    }
}
