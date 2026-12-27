//! How much a QUIC connection may make the relay hold. A peer can send up
//! to its connection's receive window that the relay has not read, which
//! it stops doing while the far side of a session does not read either;
//! and the relay holds up to the send window of what it wrote that the
//! peer has not acknowledged. So each window is a promise of memory.
//!
//! A connection starts with [`BASE`], enough for requests and a listener's
//! messages, and gains [`SESSION`] each way for each session it carries.
//! Both come from the hub's buffer budget (`max_buffer`), so however many
//! connections callers open, the relay never promises more memory than
//! that: when the budget is spent, new connections and sessions are
//! refused rather than buffered.
//!
//! A window moves at most itself per round trip, so [`SESSION`] is slow to
//! a distant peer. A session that needs more takes [`EXTRA`] of the same
//! budget one way at a time, while it needs it (`splice::stretch`).

use crate::hub::{Buffer, Hub};
use quinn::{Connection, VarInt};
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// A connection's window each way while it carries no session.
pub const BASE: u32 = 64 * 1024;
/// What each session adds to its connection's windows. Budget 1 MiB per
/// QUIC-to-QUIC session.
pub const SESSION: u32 = 256 * 1024;
/// The most one stream may have in flight toward the relay. quinn sets it
/// once per connection, so it is what a stretched session needs, and a
/// session that is not stretched is held to less by its connection only.
pub const STREAM: u32 = 1024 * 1024;
/// What a stretched session adds one way, so that even a stream the relay
/// has stopped reading leaves the connection's other sessions theirs.
pub const EXTRA: u32 = STREAM - SESSION;

/// The buffer budget a connection takes before its handshake, for both
/// of its base windows.
#[must_use]
pub fn base_cost() -> u64 {
    2 * u64::from(BASE)
}

/// One of a connection's windows, from the relay's side.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Way {
    Receive,
    Send,
}

/// Whom a session may take [`EXTRA`] from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Need {
    /// It would go faster: only from budget others are unlikely to want.
    Speed,
    /// It is holding up its connection: from all the caller may have.
    Room,
}

/// What a connection's windows are sized to.
#[derive(Debug, Default)]
struct Sizes {
    sessions: u32,
    receive_extra: u32,
    send_extra: u32,
    /// Extra room given back that the peer may still fill.
    owed: Vec<Owed>,
}

/// QUIC cannot take back what it let a peer send: a smaller receive window
/// counts only once that many bytes more were read. Until then the memory
/// is still promised, so the budget stays charged.
#[derive(Debug)]
struct Owed {
    _buffer: Buffer,
    left: u64,
    since: Instant,
}

/// One connection's windows, sized to the sessions it carries.
#[derive(Debug)]
pub struct Window {
    // Retry-validated identity. Quinn's current path can still be provisional.
    pub(super) address: std::net::IpAddr,
    connection: Connection,
    sizes: Mutex<Sizes>,
}

impl Window {
    #[must_use]
    pub fn new(connection: Connection, address: std::net::IpAddr) -> Arc<Self> {
        Arc::new(Self {
            address,
            connection,
            sizes: Mutex::default(),
        })
    }

    /// Widens the windows for one more session, while the result lives;
    /// `None` when the hub's budget, or this caller's share of it, cannot
    /// cover it. Counted against the connection's original address.
    pub fn widen(self: &Arc<Self>, hub: &Arc<Hub>) -> Option<Widened> {
        let buffer = hub.reserve_buffer(self.address, 2 * u64::from(SESSION))?;
        self.change(|sizes| sizes.sessions = sizes.sessions.saturating_add(1));
        Some(Widened {
            _buffer: buffer,
            hub: Arc::clone(hub),
            receive: None,
            send: None,
            window: Arc::clone(self),
        })
    }

    fn sizes(&self) -> MutexGuard<'_, Sizes> {
        self.sizes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts `bytes` the relay read from the peer since `from` against the
    /// room it was still owed by then, freeing what is paid off.
    fn read(&self, mut bytes: u64, from: Instant) {
        let mut sizes = self.sizes();
        for owed in &mut sizes.owed {
            if owed.since <= from {
                let paid = owed.left.min(bytes);
                owed.left -= paid;
                bytes -= paid;
            }
        }
        sizes.owed.retain(|owed| owed.left > 0);
    }

    /// Applies `change` and sizes the windows to the result, under one lock
    /// so concurrent changes apply in order.
    fn change(&self, change: impl FnOnce(&mut Sizes)) {
        let mut sizes = self.sizes();
        let before = (bytes(&sizes, Way::Receive), bytes(&sizes, Way::Send));
        change(&mut sizes);
        let (receive, send) = (bytes(&sizes, Way::Receive), bytes(&sizes, Way::Send));
        if receive != before.0
            && let Ok(window) = VarInt::from_u64(receive)
        {
            self.connection.set_receive_window(window);
        }
        if send != before.1 {
            self.connection.set_send_window(send);
        }
    }
}

/// A connection's window one way.
fn bytes(sizes: &Sizes, way: Way) -> u64 {
    let extra = match way {
        Way::Receive => sizes.receive_extra,
        Way::Send => sizes.send_extra,
    };
    u64::from(BASE)
        + u64::from(sizes.sessions) * u64::from(SESSION)
        + u64::from(extra) * u64::from(EXTRA)
}

/// One session's share of its connection's windows.
#[derive(Debug)]
pub struct Widened {
    _buffer: Buffer,
    hub: Arc<Hub>,
    receive: Option<Buffer>,
    send: Option<Buffer>,
    window: Arc<Window>,
}

impl Widened {
    /// The connection's round trip, as measured now.
    #[must_use]
    pub fn round_trip(&self) -> Duration {
        self.window.connection.rtt()
    }

    #[must_use]
    pub fn is_stretched(&self, way: Way) -> bool {
        match way {
            Way::Receive => self.receive.is_some(),
            Way::Send => self.send.is_some(),
        }
    }

    /// Takes [`EXTRA`] one way, unless it has it. Says whether it has it now.
    pub fn stretch(&mut self, way: Way, need: Need) -> bool {
        if self.is_stretched(way) {
            return true;
        }
        let (address, extra) = (self.window.address, u64::from(EXTRA));
        let buffer = match need {
            Need::Speed => self.hub.reserve_spare(address, extra),
            Need::Room => self.hub.reserve_buffer(address, extra),
        };
        let Some(buffer) = buffer else {
            return false;
        };
        match way {
            Way::Receive => self.receive = Some(buffer),
            Way::Send => self.send = Some(buffer),
        }
        self.window.change(|sizes| {
            let extra = extra_mut(sizes, way);
            *extra = extra.saturating_add(1);
        });
        true
    }

    /// Notes `bytes` the relay read from this session since `from`.
    pub fn read(&self, bytes: u64, from: Instant) {
        self.window.read(bytes, from);
    }

    /// Gives back what [`Self::stretch`] took one way. What the peer may
    /// still send stays charged until as much was read ([`Self::read`]).
    pub fn relax(&mut self, way: Way) {
        let held = match way {
            Way::Receive => self.receive.take(),
            Way::Send => self.send.take(),
        };
        let Some(buffer) = held else {
            return;
        };
        self.window.change(|sizes| {
            let extra = extra_mut(sizes, way);
            *extra = extra.saturating_sub(1);
            if way == Way::Receive {
                sizes.owed.push(Owed {
                    _buffer: buffer,
                    left: u64::from(EXTRA),
                    since: Instant::now(),
                });
            }
        });
    }
}

fn extra_mut(sizes: &mut Sizes, way: Way) -> &mut u32 {
    match way {
        Way::Receive => &mut sizes.receive_extra,
        Way::Send => &mut sizes.send_extra,
    }
}

impl Drop for Widened {
    fn drop(&mut self) {
        self.relax(Way::Receive);
        self.relax(Way::Send);
        self.window
            .change(|sizes| sizes.sessions = sizes.sessions.saturating_sub(1));
    }
}
