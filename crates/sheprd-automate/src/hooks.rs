//! Webhook deliveries from remote control (`docs/webhooks-plan.md`), over
//! `hooks.sock` in the daemon's state directory (0600). The [`Gate`]
//! decides each one; those a trigger takes go to the daemon, which starts
//! the runs. The daemon's lock makes the socket its own, so one left by a
//! daemon that died is replaced.
//!
//! Remote control hands deliveries over only where there are Unix sockets,
//! so the rest of this is not built elsewhere.

#[cfg(unix)]
use crate::{logbook::Logbook, paths::Paths};
#[cfg(unix)]
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    thread::JoinHandle,
};

pub mod address;
#[cfg(unix)]
mod admission;
#[cfg(unix)]
pub mod catch_up;
#[cfg(unix)]
pub(crate) mod gate;
#[cfg(unix)]
pub mod nudges;
#[cfg(unix)]
pub mod ranges;

#[cfg(unix)]
pub use gate::{Entry, Fired, Gate, Registry};

/// Forgets those of `recorded` GitHub no longer has among all it `listed`
/// for `repo`, and returns their names.
pub(crate) fn forget_deleted(
    store: &crate::store::Store,
    repo: &str,
    recorded: &[crate::store::hooks::HookRow],
    listed: &[crate::github::webhooks::RepoHook],
) -> crate::Result<Vec<String>> {
    // A full page may not be all of them.
    if listed.len() >= crate::github::webhooks::LISTED {
        return Ok(Vec::new());
    }
    let ids = listed.iter().map(|hook| hook.id).collect::<Vec<_>>();
    store.forget_deleted_hooks(repo, recorded, &ids)
}

/// Deliveries the daemon holds; past it they are answered 429.
#[cfg(unix)]
pub const QUEUE: usize = 16;
/// Deliveries on their way to the daemon. More than [`QUEUE`], as a burst
/// for one coalescing window holds one place.
#[cfg(unix)]
pub const CHANNEL: usize = 64;

/// Listens until `stop` is set, answering each delivery; `None` when it
/// cannot bind, which it logs.
#[cfg(unix)]
pub fn listen(
    paths: &Paths,
    log: &Logbook,
    stop: Arc<AtomicBool>,
    mut gate: Gate,
    fired: SyncSender<Fired>,
) -> Option<JoinHandle<()>> {
    use std::{os::unix::fs::PermissionsExt, os::unix::net::UnixListener, time::Duration};
    let path = paths.hooks_socket();
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(error) => {
            log.warn(format!(
                "webhooks: could not listen on {}: {error}",
                path.display()
            ));
            return None;
        }
    };
    if let Err(error) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .and_then(|()| listener.set_nonblocking(true))
    {
        log.warn(format!(
            "webhooks: could not secure {}: {error}",
            path.display()
        ));
        let _ = std::fs::remove_file(&path);
        return None;
    }
    let log = log.clone();
    Some(std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => answer(stream, &log, &mut gate, &fired),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(error) => {
                    log.warn(format!("webhooks: accept failed: {error}"));
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
        let _ = std::fs::remove_file(&path);
    }))
}

/// Reads one delivery and answers it. Remote control gives each delivery 5
/// seconds, and so does this side.
#[cfg(unix)]
fn answer(
    stream: std::os::unix::net::UnixStream,
    log: &Logbook,
    gate: &mut Gate,
    fired: &SyncSender<Fired>,
) {
    use sheprd_remote_control::hooks::{Answer, read_delivery, write_answer};
    use std::sync::mpsc::TrySendError;
    let timeout = Some(std::time::Duration::from_secs(5));
    let mut stream = stream;
    if stream.set_nonblocking(false).is_err()
        || stream.set_read_timeout(timeout).is_err()
        || stream.set_write_timeout(timeout).is_err()
    {
        return;
    }
    let status = match read_delivery(&mut stream) {
        Ok((delivery, body)) => match gate.decide(&delivery, &body) {
            gate::Outcome::Answer(status) => status,
            gate::Outcome::Fire(one) => {
                let sent = gate::Sent::of(&one, body.len());
                let status = match fired.try_send(*one) {
                    Ok(()) => 202,
                    Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                        log.warn("webhooks: a delivery came while the queue was full");
                        429
                    }
                };
                gate.fired(sent, status);
                status
            }
        },
        Err(error) => {
            log.warn(format!("webhooks: a delivery did not read: {error}"));
            return;
        }
    };
    let _ = write_answer(&mut stream, Answer { status });
}

#[cfg(all(test, unix))]
mod tests;
