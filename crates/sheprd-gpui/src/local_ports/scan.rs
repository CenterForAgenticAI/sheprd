//! The step that lists this computer's TCP listeners.
//!
//! [`listeners`] reads the socket tables inside this process, through
//! libproc on macOS and `/proc` on Linux, so a scan starts no `lsof` or `ss`
//! and costs a few milliseconds rather than a process launch. The OS shows
//! another user's sockets without their process, or not at all, so those
//! never come back here; [`super::process::describe`] drops any that do.

use crate::listening_ports::Bind;
use listeners::{Protocol, SocketState};

/// Sockets kept, lowest port first; the rest are ignored.
pub(super) const MAX_SOCKETS: usize = 1024;

/// One listening socket: the process holding it, and where it listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Socket {
    pub pid: u32,
    pub number: u16,
    pub bind: Bind,
    /// The OS's name for the process, untrusted text that
    /// [`super::process::describe`] bounds before showing it.
    pub process: String,
}

/// This computer's listening TCP sockets, as [`sockets`] keeps them.
pub(super) fn read() -> std::io::Result<Vec<Socket>> {
    // The library's error is not `Send`; its text is what it says.
    let all = listeners::get_all().map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(sockets(all))
}

/// The listening TCP sockets in `all`, which also holds UDP and connected
/// ones. Each process's IPv4 and IPv6 sockets on one number are one row,
/// kept at the wider of the two binds; the result is sorted by port, then
/// pid, and holds at most [`MAX_SOCKETS`].
pub(crate) fn sockets(all: impl IntoIterator<Item = listeners::Listener>) -> Vec<Socket> {
    let mut sockets: Vec<Socket> = all
        .into_iter()
        .filter(|listener| {
            listener.protocol == Protocol::TCP
                && listener.state == SocketState::Listen
                && listener.process.pid > 0
                && listener.socket.port() > 0
        })
        .map(|listener| Socket {
            pid: listener.process.pid,
            number: listener.socket.port(),
            bind: Bind::of(listener.socket.ip()),
            process: listener.process.name,
        })
        .collect();
    sockets.sort_by(|a, b| {
        (a.number, a.pid)
            .cmp(&(b.number, b.pid))
            .then(b.bind.reach().cmp(&a.bind.reach()))
    });
    sockets.dedup_by(|later, kept| later.number == kept.number && later.pid == kept.pid);
    sockets.truncate(MAX_SOCKETS);
    sockets
}
