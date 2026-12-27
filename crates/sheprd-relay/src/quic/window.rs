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
//!
//! QUIC cannot take back what it let a peer send, so a session that ends
//! leaves its receive window behind. The next one takes that over rather
//! than add to it. Until then any open stream may fill it, a session's by
//! [`EXTRA`] past its own share and any other by [`STREAM`], and as much as
//! those open could use is still charged.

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

/// How many [`SESSION`]s an [`EXTRA`] is, as it is reserved.
const EXTRA_UNITS: usize = (EXTRA / SESSION) as usize;

/// What a connection's windows are sized to.
#[derive(Clone, Copy, Debug, Default)]
struct Sizes {
    sessions: u32,
    /// Open streams that are not sessions: requests, and a listener's own.
    streams: u32,
    receive_extra: u32,
    send_extra: u32,
    /// Receive window that ended sessions left, for the next to take over.
    spare: u64,
    /// Receive window taken back since, which the peer may use all the same
    /// until the relay has read as much more.
    debt: u64,
}

impl Sizes {
    fn receive(&self) -> u64 {
        window(self.sessions, self.receive_extra) + self.spare
    }

    fn send(&self) -> u64 {
        window(self.sessions, self.send_extra)
    }

    /// How many [`SESSION`]s of what is left over the open streams could
    /// still fill. Reading a stream does not empty it: a peer may leave a
    /// gap, and all that follows waits for it.
    fn exposed(&self) -> usize {
        let small = self.sessions.saturating_sub(self.receive_extra);
        let room =
            u64::from(small) * u64::from(EXTRA) + u64::from(self.streams) * u64::from(STREAM);
        let bytes = (self.spare + self.debt).min(room);
        usize::try_from(bytes.div_ceil(u64::from(SESSION))).unwrap_or(usize::MAX)
    }

    /// Takes over up to `bytes` of what is left over.
    fn reuse(&mut self, bytes: u32) {
        self.spare = self.spare.saturating_sub(bytes.into());
    }
}

fn window(sessions: u32, extra: u32) -> u64 {
    u64::from(BASE) + u64::from(sessions) * u64::from(SESSION) + u64::from(extra) * u64::from(EXTRA)
}

#[derive(Debug, Default)]
struct State {
    sizes: Sizes,
    /// What pays for [`Sizes::exposed`], a [`SESSION`] each.
    cover: Vec<Buffer>,
    /// When `debt` was last added to.
    since: Option<Instant>,
}

impl State {
    /// Reserves `units` for a session, and what `next` leaves exposed.
    /// What covered more than that before goes to the session first.
    fn fund(
        &mut self,
        next: &Sizes,
        units: usize,
        reserve: impl Fn() -> Option<Buffer>,
    ) -> Option<Vec<Buffer>> {
        let exposed = next.exposed();
        let short = (exposed + units).saturating_sub(self.cover.len());
        let more: Option<Vec<Buffer>> = (0..short).map(|_| reserve()).collect();
        self.cover.extend(more?);
        let mut taken = self.cover.split_off(exposed);
        taken.truncate(units);
        Some(taken)
    }
}

/// One connection's windows, sized to the sessions it carries.
#[derive(Debug)]
pub struct Window {
    // Retry-validated identity. Quinn's current path can still be provisional.
    pub(super) address: std::net::IpAddr,
    connection: Connection,
    state: Mutex<State>,
}

impl Window {
    #[must_use]
    pub fn new(connection: Connection, address: std::net::IpAddr) -> Arc<Self> {
        Arc::new(Self {
            address,
            connection,
            state: Mutex::default(),
        })
    }

    /// Widens the windows for one more session, while the result lives;
    /// `None` when the hub's budget, or this caller's share of it, cannot
    /// cover it. Counted against the connection's original address.
    pub fn widen(self: &Arc<Self>, hub: &Arc<Hub>) -> Option<Widened> {
        let reserve = || hub.reserve_buffer(self.address, SESSION.into());
        let send = reserve()?;
        let mut state = self.state();
        let mut next = state.sizes;
        next.sessions = next.sessions.saturating_add(1);
        next.reuse(SESSION);
        let receive = state.fund(&next, 1, reserve)?;
        self.apply(&mut state, next);
        drop(state);
        Some(Widened {
            hub: Arc::clone(hub),
            receive,
            receive_extra: Vec::new(),
            _send: send,
            send_extra: None,
            window: Arc::clone(self),
        })
    }

    /// Counts one more stream that is not a session, while the result
    /// lives; `None` when the budget cannot cover what it could fill.
    pub fn open(self: &Arc<Self>, hub: &Arc<Hub>) -> Option<Opened> {
        let mut state = self.state();
        let mut next = state.sizes;
        next.streams = next.streams.saturating_add(1);
        state.fund(&next, 0, || {
            hub.reserve_buffer(self.address, SESSION.into())
        })?;
        self.apply(&mut state, next);
        drop(state);
        Some(Opened(Arc::clone(self)))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts `bytes` the relay read from the peer since `from` against
    /// what it took back by then. Once that is settled it takes back a
    /// little more of what no session took over, so a busy connection
    /// comes down to what it uses.
    fn read(&self, bytes: u64, from: Instant) {
        let mut state = self.state();
        let mut next = state.sizes;
        if state.since.is_none_or(|since| since <= from) {
            next.debt = next.debt.saturating_sub(bytes);
        }
        if next.debt == 0 && next.spare > 0 {
            let back = next.spare.min(SESSION.into());
            next.spare -= back;
            next.debt = back;
            state.since = Some(Instant::now());
        }
        self.apply(&mut state, next);
        state.cover.truncate(next.exposed());
    }

    /// Leaves behind the receive window `held` paid for, after `change`.
    /// `held` covers whatever that exposes; the rest is given back.
    fn leave(&self, held: Vec<Buffer>, change: impl FnOnce(&mut Sizes)) {
        let mut state = self.state();
        let mut next = state.sizes;
        change(&mut next);
        next.spare += u64::try_from(held.len()).unwrap_or(0) * u64::from(SESSION);
        self.apply(&mut state, next);
        state.cover.extend(held);
        state.cover.truncate(next.exposed());
    }

    /// Sizes the windows to `next`, under the lock so that concurrent
    /// changes apply in order.
    fn apply(&self, state: &mut State, next: Sizes) {
        let before = std::mem::replace(&mut state.sizes, next);
        if next.receive() != before.receive()
            && let Ok(window) = VarInt::from_u64(next.receive())
        {
            self.connection.set_receive_window(window);
        }
        if next.send() != before.send() {
            self.connection.set_send_window(next.send());
        }
    }
}

/// An open stream that is not a session.
#[derive(Debug)]
pub struct Opened(Arc<Window>);

impl Drop for Opened {
    fn drop(&mut self) {
        self.0.leave(Vec::new(), |sizes| {
            sizes.streams = sizes.streams.saturating_sub(1);
        });
    }
}

/// One session's share of its connection's windows.
#[derive(Debug)]
pub struct Widened {
    hub: Arc<Hub>,
    receive: Vec<Buffer>,
    receive_extra: Vec<Buffer>,
    _send: Buffer,
    send_extra: Option<Buffer>,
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
            Way::Receive => !self.receive_extra.is_empty(),
            Way::Send => self.send_extra.is_some(),
        }
    }

    /// Takes [`EXTRA`] one way, unless it has it. Says whether it has it now.
    pub fn stretch(&mut self, way: Way, need: Need) -> bool {
        if self.is_stretched(way) {
            return true;
        }
        let (hub, address) = (&self.hub, self.window.address);
        let reserve = |bytes: u32| match need {
            Need::Speed => hub.reserve_spare(address, bytes.into()),
            Need::Room => hub.reserve_buffer(address, bytes.into()),
        };
        let mut state = self.window.state();
        let mut next = state.sizes;
        match way {
            Way::Receive => {
                next.receive_extra = next.receive_extra.saturating_add(1);
                next.reuse(EXTRA);
                let Some(extra) = state.fund(&next, EXTRA_UNITS, || reserve(SESSION)) else {
                    return false;
                };
                self.receive_extra = extra;
            }
            Way::Send => {
                next.send_extra = next.send_extra.saturating_add(1);
                let Some(extra) = reserve(EXTRA) else {
                    return false;
                };
                self.send_extra = Some(extra);
            }
        }
        self.window.apply(&mut state, next);
        true
    }

    /// Notes `bytes` the relay read from this session since `from`.
    pub fn read(&self, bytes: u64, from: Instant) {
        self.window.read(bytes, from);
    }

    /// Gives back what [`Self::stretch`] took one way, but for what the
    /// peer may still use.
    pub fn relax(&mut self, way: Way) {
        if !self.is_stretched(way) {
            return;
        }
        match way {
            Way::Receive => {
                let held = std::mem::take(&mut self.receive_extra);
                self.window.leave(held, |sizes| {
                    sizes.receive_extra = sizes.receive_extra.saturating_sub(1);
                });
            }
            Way::Send => {
                self.window.leave(Vec::new(), |sizes| {
                    sizes.send_extra = sizes.send_extra.saturating_sub(1);
                });
                self.send_extra = None;
            }
        }
    }
}

impl Drop for Widened {
    fn drop(&mut self) {
        self.relax(Way::Receive);
        self.relax(Way::Send);
        let held = std::mem::take(&mut self.receive);
        self.window.leave(held, |sizes| {
            sizes.sessions = sizes.sessions.saturating_sub(1);
        });
    }
}
