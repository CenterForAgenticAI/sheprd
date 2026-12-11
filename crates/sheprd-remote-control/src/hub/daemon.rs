//! The connection to this machine's Herdr daemon: an inactive client (no
//! surface interest, so it never sizes a pane) whose snapshots become the
//! [`Layout`] phones list. Herdr takes neither input nor endpoint requests
//! from an inactive client; those go through [`super::api`]. A worker
//! thread owns the blocking I/O; the server only reads the layout.

use super::{
    layout::{self, Chats, Layout},
    recency::AgentTimes,
};
use sheprd_client::{ClientEvent, ClientHandle, ConnectOptions, ConnectTarget};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tokio::sync::watch;

/// How long the worker waits before connecting again, and how often it
/// looks for a socket that is not there yet.
const RETRY: Duration = Duration::from_secs(3);
/// The longest wait between attempts that keep failing: each failed attempt
/// logs, so a socket no daemon answers must not grow the log every few seconds.
const MAX_RETRY: Duration = Duration::from_secs(60);

pub(crate) struct Daemon {
    shared: Arc<Shared>,
}

struct Shared {
    /// The live connection's handle, to disconnect on drop.
    handle: Mutex<Option<ClientHandle>>,
    layout: watch::Sender<Arc<Layout>>,
    /// The Herdr 1 session its workspaces are in, when its name is known.
    session: Option<String>,
    stop: AtomicBool,
    /// The worker returned; only a WSL session's does on its own.
    ended: AtomicBool,
}

impl Daemon {
    /// Starts the worker, which connects now and again whenever the daemon
    /// goes away, and names `session` on every workspace it lists. A WSL
    /// session is connected to once: its bridge starts a server that is down
    /// and boots a stopped distribution, so what the user stopped would come
    /// straight back. The session listing decides when it is worth following
    /// again.
    pub(crate) fn start(
        layout: watch::Sender<Arc<Layout>>,
        target: ConnectTarget,
        session: Option<String>,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            handle: Mutex::new(None),
            layout,
            session,
            stop: AtomicBool::new(false),
            ended: AtomicBool::new(false),
        });
        let worker = shared.clone();
        thread::Builder::new()
            .name("herdr-remote-daemon".into())
            .spawn(move || run(&worker, &target))?;
        Ok(Self { shared })
    }

    /// A daemon that never connects, for tests that must not reach a real
    /// Herdr.
    #[cfg(test)]
    pub(crate) fn offline(layout: watch::Sender<Arc<Layout>>) -> Self {
        Self {
            shared: Arc::new(Shared {
                handle: Mutex::new(None),
                layout,
                session: None,
                stop: AtomicBool::new(true),
                ended: AtomicBool::new(false),
            }),
        }
    }

    /// Whether the worker has stopped for good.
    pub(crate) fn ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire)
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(handle) = lock(&self.shared.handle).take() {
            handle.disconnect();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn run(shared: &Shared, target: &ConnectTarget) {
    // Outlives a connection: a reconnect to the same boot keeps the times.
    let mut times = AgentTimes::default();
    let wsl = matches!(target, ConnectTarget::Wsl { .. });
    let mut delay = RETRY;
    while !shared.stop.load(Ordering::Acquire) {
        // Without Herdr 1 its socket never appears: wait for it quietly
        // rather than logging a failed connection every few seconds.
        if socket_absent(target) {
            delay = RETRY;
            thread::sleep(RETRY);
            continue;
        }
        let served = sheprd_client::connect_with_surface_active(
            target.clone(),
            ConnectOptions::default(),
            false,
        )
        .is_ok_and(|client| {
            let chats = if wsl { Chats::Terminals } else { Chats::Linked };
            serve(shared, client, &mut times, chats)
        });
        *lock(&shared.handle) = None;
        shared.layout.send_replace(Arc::new(Layout::default()));
        if wsl {
            break;
        }
        if served {
            delay = RETRY;
        }
        thread::sleep(delay);
        delay = next_retry(delay);
    }
    shared.ended.store(true, Ordering::Release);
}

/// Doubles a failed attempt's wait, up to [`MAX_RETRY`].
fn next_retry(delay: Duration) -> Duration {
    delay.saturating_mul(2).min(MAX_RETRY)
}

/// Whether a local target's socket is missing, so connecting would fail.
/// Windows pipes have no file at their path, so there it is never known.
fn socket_absent(target: &ConnectTarget) -> bool {
    cfg!(unix)
        && target
            .socket_path()
            .is_ok_and(|path| !path.try_exists().unwrap_or(true))
}

/// Follows one connection until it ends; whether the daemon answered with a
/// snapshot, so the next attempt need not back off.
fn serve(
    shared: &Shared,
    client: sheprd_client::Client,
    times: &mut AgentTimes,
    chats: Chats,
) -> bool {
    let handle = client.handle.clone();
    *lock(&shared.handle) = Some(handle.clone());
    let mut served = false;
    while let Ok(event) = client.events.recv() {
        if shared.stop.load(Ordering::Acquire) {
            handle.disconnect();
            return served;
        }
        match event {
            ClientEvent::Snapshot(snapshot) => {
                served = true;
                let mut next = layout::project_with(&snapshot, chats);
                if let Some(session) = &shared.session {
                    next.name_session(session);
                }
                times.stamp(&snapshot, &mut next, crate::web::now_ms());
                shared.layout.send_if_modified(|current| {
                    let changed = **current != next;
                    if changed {
                        *current = Arc::new(next);
                    }
                    changed
                });
            }
            ClientEvent::Disconnected { .. } => return served,
            _ => {}
        }
    }
    served
}

#[cfg(test)]
#[path = "daemon/tests.rs"]
mod tests;
