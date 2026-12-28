//! Carries bytes between a dialer and the listener that accepted it, each
//! way on its own so a throttled direction never stalls the other. Bytes
//! are opaque ciphertext: they are counted, never read or logged.
//!
//! When either side ends, the session ends: a WebSocket has no half-close,
//! and the peers' own protocol says goodbye before closing.
//!
//! A session idles out when nothing crosses it for the idle timeout. A
//! WebSocket ping or pong from either peer counts as something: the relay
//! answers it as any WebSocket does, never forwards it, and charges it to
//! no bandwidth budget. QUIC has no ping a stream carries (its PINGs keep
//! the connection, not one stream), so a QUIC peer keeps a quiet session
//! with bytes of its own.

mod peer;
mod stretch;

pub use peer::Peer;

use crate::{
    bucket::Throttle,
    guard::SLOW,
    hub::{Session, Window},
    metrics::{Direction, Dropped, End, Offense, Throttled},
};
use axum::body::Bytes;
use peer::{Next, Sink, Source};
use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Duration,
};
use stretch::{Flow, Stretch};
use tokio::time::{Instant, sleep_until, timeout};

/// How long ending a side may take once the session is over.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// How often the watchdog checks for idleness.
const WATCH: Duration = Duration::from_secs(1);

/// WebSocket close codes a peer may see from the relay.
pub use crate::socket::code;

/// Bounds one session runs under.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    /// Bytes per second each way; zero is unlimited.
    pub bandwidth: u64,
    pub idle: Duration,
    pub longest: Duration,
    /// The most bytes read from a stream at once.
    pub chunk: usize,
}

/// What each side of a session has been charged for so far, and whether
/// either side is over its hourly transfer budget. Kept outside the
/// watchdog, which is dropped when a pump finishes, so the rest is settled
/// after.
#[derive(Debug, Default)]
pub(crate) struct Ledger {
    from_dialer: AtomicU64,
    from_listener: AtomicU64,
    /// Either side is over budget, so both directions run at [`SLOW`].
    slow: AtomicBool,
}

/// The throttles one direction runs under.
#[derive(Clone, Copy, Debug)]
struct Lane<'a> {
    /// The session's bandwidth, if limited.
    session: Option<&'a Throttle>,
    /// [`SLOW`], while the ledger says a side is over budget.
    slow: Option<&'a Throttle>,
    ledger: &'a Ledger,
    flow: &'a Flow,
}

/// Runs a session until a peer leaves, it idles, it expires, the listener
/// revokes the key it was dialed with, or either side is banned. A side
/// that breaks the protocol is counted toward a ban, and every second each
/// side's bytes are charged to its hourly transfer budget. `windows` is
/// what the dialer's and the listener's QUIC connections granted it, held
/// until it is over.
pub async fn splice(dialer: Peer, listener: Peer, session: Session, windows: [Option<Window>; 2]) {
    splice_until(dialer, listener, session, windows, std::future::pending()).await;
}

/// As [`splice`], and over as soon as `done` is, even while a write waits on
/// a peer or a throttle, which a dialer that only left does not interrupt.
pub(crate) async fn splice_until(
    dialer: Peer,
    listener: Peer,
    session: Session,
    windows: [Option<Window>; 2],
    done: impl Future<Output = ()>,
) {
    let bounds = session.bounds();
    let flows = [Flow::default(), Flow::default()];
    let mut stretch = Stretch::new(windows);
    let (mut from_dialer, mut to_dialer) = dialer.split();
    let (mut from_listener, mut to_listener) = listener.split();
    let last = AtomicU64::new(0);
    let ledger = Ledger::default();
    let started = Instant::now();
    let up = Throttle::new(bounds.bandwidth);
    let down = Throttle::new(bounds.bandwidth);
    let slow_up = Throttle::new(SLOW);
    let slow_down = Throttle::new(SLOW);
    let end = {
        let pump_up = pump(
            &mut from_dialer,
            &mut to_listener,
            Direction::FromDialer,
            Lane {
                session: up.as_ref(),
                slow: slow_up.as_ref(),
                ledger: &ledger,
                flow: &flows[0],
            },
            &session,
            &last,
            started,
            bounds.chunk,
        );
        let pump_down = pump(
            &mut from_listener,
            &mut to_dialer,
            Direction::FromListener,
            Lane {
                session: down.as_ref(),
                slow: slow_down.as_ref(),
                ledger: &ledger,
                flow: &flows[1],
            },
            &session,
            &last,
            started,
            bounds.chunk,
        );
        tokio::select! {
            end = pump_up => end,
            end = pump_down => end,
            end = watchdog(&session, &ledger, &last, started, &bounds, (&mut stretch, &flows)) => end,
            () = session.revoked() => End::Revoked,
            () = session.banned() => End::Banned,
            () = done => End::Closed,
        }
    };
    settle(&session, &ledger);
    session.metrics().ended(end, session.started.elapsed());
    session.metrics().signals.session_carried(
        session.traffic.from_dialer.load(Relaxed),
        session.traffic.from_listener.load(Relaxed),
    );
    let _ = tokio::join!(
        timeout(CLOSE_TIMEOUT, to_dialer.finish(end, from_dialer)),
        timeout(CLOSE_TIMEOUT, to_listener.finish(end, from_listener)),
    );
}

/// Moves bytes from `from` to `to` until either side ends.
#[allow(clippy::too_many_arguments)]
async fn pump(
    from: &mut Source,
    to: &mut Sink,
    direction: Direction,
    lane: Lane<'_>,
    session: &Session,
    last: &AtomicU64,
    started: Instant,
    chunk: usize,
) -> End {
    let counter = match direction {
        Direction::FromDialer => &session.traffic.from_dialer,
        Direction::FromListener => &session.traffic.from_listener,
    };
    let metrics = session.metrics();
    let heard = || {
        let since = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        last.store(since, Relaxed);
    };
    loop {
        let bytes = match lane.flow.read(from.next(chunk)).await {
            Next::Data(bytes) => bytes,
            // A ping keeps the session from idling, so peers need no
            // keepalive of their own inside it. It carries nothing, so no
            // throttle or budget is charged for it.
            Next::Alive => {
                heard();
                continue;
            }
            Next::DecodeError => return End::Protocol,
            Next::Violation => {
                // Only the side that broke the protocol is counted.
                let culprit = match direction {
                    Direction::FromDialer => session.dialer(),
                    Direction::FromListener => session.listener(),
                };
                metrics.signals.dropped(Dropped::Protocol);
                session.hub_arc().offend(culprit, Offense::Malformed);
                return End::Protocol;
            }
            Next::End => return End::Closed,
        };
        let length = bytes.len();
        if let Some(throttle) = lane.session {
            let wait = throttle.take(length).await;
            if !wait.is_zero() {
                metrics.throttled(Throttled::Session, wait);
            }
        }
        if let (true, Some(slow)) = (lane.ledger.slow.load(Relaxed), lane.slow) {
            let wait = slow.take(length).await;
            if !wait.is_zero() {
                metrics.throttled(Throttled::Budget, wait);
            }
        }
        if let Some(total) = session.hub().total_throttle(direction) {
            let wait = total.take(length).await;
            if !wait.is_zero() {
                metrics.throttled(Throttled::Total, wait);
            }
        }
        let (sent, waited) = lane.flow.write(send(to, bytes)).await;
        if waited {
            metrics.signals.backpressure(direction);
        }
        if !sent {
            metrics.signals.dropped(Dropped::PeerGone);
            // STOP_SENDING need not mean EOF in the other direction. Keep
            // polling the opposite pump (and revocation) for the last bytes.
            tokio::time::sleep(CLOSE_TIMEOUT).await;
            return End::Closed;
        }
        counter.fetch_add(length as u64, Relaxed);
        metrics.carried(direction, length);
        if session.is_web() {
            metrics.signals.web_carried(direction, length);
        }
        heard();
    }
}

/// Sends `bytes`: whether they went, and whether the write had to wait for
/// the peer to take what came before. A pause Tokio imposes on a busy task
/// is not the peer's.
async fn send(to: &mut Sink, bytes: Bytes) -> (bool, bool) {
    let mut waited = false;
    let mut sending = std::pin::pin!(to.send(bytes));
    let sent = std::future::poll_fn(|cx| {
        let turn = sending.as_mut().poll(cx);
        waited |= turn.is_pending() && tokio::task::coop::has_budget_remaining();
        turn
    })
    .await;
    (sent, waited)
}

/// Charges each side for what it sent since the last charge, then notes
/// whether either side is now over its budget. Only the sender is charged:
/// a computer is not banned for what a busy phone sends it, nor the phone
/// for what it downloads. A webhook's sender is not on the session, so its
/// bytes are not charged here: `hooks::serve` keeps a budget of its own.
pub(crate) fn settle(session: &Session, ledger: &Ledger) {
    let hub = session.hub_arc();
    let sides = [
        (
            true,
            session.dialer(),
            &session.traffic.from_dialer,
            &ledger.from_dialer,
        ),
        (
            false,
            session.listener(),
            &session.traffic.from_listener,
            &ledger.from_listener,
        ),
    ];
    for (from_dialer, address, sent, charged) in sides {
        let sent = sent.load(Relaxed);
        let before = charged.swap(sent, Relaxed);
        if sent > before && !(from_dialer && session.is_hook()) {
            hub.charge(address, sent - before);
        }
    }
    let slow = hub.over_budget(session.dialer()) || hub.over_budget(session.listener());
    ledger.slow.store(slow, Relaxed);
}

/// Resolves when the session has idled or run too long, or holds up its
/// connection. Each turn also charges what crossed since the last one to
/// each side's budget, and sizes the session's windows to it.
async fn watchdog(
    session: &Session,
    ledger: &Ledger,
    last: &AtomicU64,
    started: Instant,
    bounds: &Bounds,
    (stretch, flows): (&mut Stretch, &[Flow; 2]),
) -> End {
    let deadline = started + bounds.longest;
    loop {
        settle(session, ledger);
        let quiet_since = started + Duration::from_millis(last.load(Relaxed));
        let idle_at = quiet_since + bounds.idle;
        if Instant::now() >= deadline {
            return End::Expired;
        }
        if Instant::now() >= idle_at {
            return End::Idle;
        }
        let carried = [
            session.traffic.from_dialer.load(Relaxed),
            session.traffic.from_listener.load(Relaxed),
        ];
        if !stretch.turn(carried, flows, session.is_web()) {
            return End::Idle;
        }
        sleep_until(idle_at.min(deadline).min(Instant::now() + WATCH)).await;
    }
}
