//! Stops the daemon gracefully on Ctrl-C, `SIGTERM`, `SIGHUP`, or a closed
//! console.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use sheprd_client::signals::ShutdownWatcher;
use tokio::sync::watch;

/// How often the watching thread looks whether the daemon stopped another way.
/// A signal wakes it at once.
const ENDED_CHECK: Duration = Duration::from_secs(1);

/// Ends the watching thread when dropped.
pub(super) struct Watching(Arc<AtomicBool>);

impl Drop for Watching {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Asks the daemon to stop on the first signal and gives later ones back to
/// the system, so a second one ends the process during the drain. Tokio's own
/// signal streams keep their handlers for the life of the process, which would
/// swallow it.
pub(super) fn watch(stop: watch::Sender<bool>) -> Option<Watching> {
    let watcher = ShutdownWatcher::install()
        .inspect_err(|error| tracing::warn!(%error, "Shutdown signal watcher not installed"))
        .ok()?;
    let ended = Arc::new(AtomicBool::new(false));
    let watching = Watching(Arc::clone(&ended));
    std::thread::Builder::new()
        .name("remote-signals".to_owned())
        .spawn(move || {
            while !ended.load(Ordering::Acquire) {
                if let Some(signal) = watcher.wait_timeout(ENDED_CHECK) {
                    // Before the drain starts, so a second signal is never lost.
                    drop(watcher);
                    tracing::info!(%signal, "Received shutdown signal; stopping");
                    stop.send_replace(true);
                    return;
                }
            }
        })
        .inspect_err(|error| tracing::warn!(%error, "Could not watch for shutdown signals"))
        .ok()?;
    Some(watching)
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Whether this process handles `SIGTERM` itself, as the kernel sees it.
    fn catches_sigterm() -> bool {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let caught = status
            .lines()
            .find_map(|line| line.strip_prefix("SigCgt:"))
            .unwrap();
        let caught = u64::from_str_radix(caught.trim(), 16).unwrap();
        caught & (1 << (rustix::process::Signal::TERM.as_raw() - 1)) != 0
    }

    #[tokio::test]
    async fn the_first_signal_stops_the_daemon_and_the_second_is_the_systems() {
        let (stop, mut stopped) = watch::channel(false);
        let _watching = watch(stop).unwrap();
        assert!(catches_sigterm());

        rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::TERM)
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), stopped.wait_for(|stop| *stop))
            .await
            .unwrap()
            .unwrap();

        assert!(!catches_sigterm());
    }
}
