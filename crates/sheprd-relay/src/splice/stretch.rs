//! Sizes a session's QUIC windows to what crosses it. Every session has a
//! small window, which is plenty nearby and slow far away: a window moves
//! once per round trip. So a session that fills one takes more while the
//! relay has memory to spare, and gives it back when it goes quiet.
//!
//! A side that stops reading leaves the other side's bytes unread here, up
//! to a whole stream's window of its connection's. That session takes the
//! same room to make up for it, so the others on the connection keep
//! theirs. When there is no room left, a session that hardly moves is ended
//! rather than let it block its neighbours. A browser reaching a web share
//! may be anyone, so it never takes more than what is spare.

use crate::hub::Window;
#[cfg(feature = "quic-server")]
use crate::quic::{Need, SESSION, Way};
use std::{
    pin::pin,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::time::Instant;

/// Turns of the watchdog, a second each, a stretched way stays quiet for
/// before it gives its room back.
#[cfg(feature = "quic-server")]
const QUIET: u8 = 10;
/// Turns a session may hold up its connection with no room to make up for
/// it before it is ended.
#[cfg(feature = "quic-server")]
const STUCK: u8 = STRIKE * if cfg!(test) { 3 } else { 10 };
/// What such a turn counts, where any other takes one off: pausing for one
/// turn, or draining for one, does not clear a session that is slow again
/// next.
#[cfg(feature = "quic-server")]
const STRIKE: u8 = 2;
/// Bytes a second below which a backlogged session holds up its connection:
/// under the pace of one over its hourly budget ([`crate::guard::SLOW`]).
#[cfg(feature = "quic-server")]
const TRICKLE: u128 = 64 * 1024;
/// The least time a turn can say anything about.
#[cfg(feature = "quic-server")]
const LEAST: Duration = Duration::from_millis(500);

/// Whether one direction's pump waits for its source, or the source for it.
#[derive(Debug, Default)]
pub(super) struct Flow {
    /// It found nothing to read since the last turn.
    hungry: AtomicBool,
    /// It finds nothing to read now.
    waiting: AtomicBool,
    /// How long writes to the far side took since the last turn, and when
    /// the one under way began.
    writing: Mutex<(Duration, Option<Instant>)>,
}

impl Flow {
    /// Runs `next`, a read of the source, noting whether it had to wait. A
    /// pause Tokio imposes on a busy task is not the source's.
    pub(super) async fn read<T>(&self, next: impl Future<Output = T>) -> T {
        let mut next = pin!(next);
        std::future::poll_fn(|cx| {
            let turn = next.as_mut().poll(cx);
            let waits = turn.is_pending() && tokio::task::coop::has_budget_remaining();
            if waits {
                self.hungry.store(true, Relaxed);
            }
            self.waiting.store(waits, Relaxed);
            turn
        })
        .await
    }

    /// Runs `write` to the far side, noting how long it took: that is the
    /// peer's doing, unlike a wait on the relay's own bandwidth limits.
    pub(super) async fn write<T>(&self, write: impl Future<Output = T>) -> T {
        self.writing().1 = Some(Instant::now());
        let written = write.await;
        let mut writing = self.writing();
        if let Some(began) = writing.1.take() {
            writing.0 += began.elapsed();
        }
        written
    }

    /// How long writes took since the last call, one under way included.
    #[cfg_attr(not(feature = "quic-server"), allow(dead_code))]
    fn blocked(&self) -> Duration {
        let mut writing = self.writing();
        let mut blocked = std::mem::take(&mut writing.0);
        if let Some(began) = &mut writing.1 {
            blocked += began.elapsed();
            *began = Instant::now();
        }
        blocked
    }

    fn writing(&self) -> MutexGuard<'_, (Duration, Option<Instant>)> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the source always had more than the pump took since the last
    /// call, so its bytes pile up.
    #[cfg_attr(not(feature = "quic-server"), allow(dead_code))]
    fn backlogged(&self) -> bool {
        let hungry = self.hungry.swap(false, Relaxed);
        !hungry && !self.waiting.load(Relaxed)
    }
}

/// One session's windows on its peers' connections.
#[derive(Debug)]
#[cfg_attr(not(feature = "quic-server"), allow(dead_code))]
pub(super) struct Stretch {
    /// The dialer's and the listener's, for those on QUIC.
    windows: [Option<Window>; 2],
    /// What each had sent at the last turn, and when that was.
    carried: [u64; 2],
    at: Instant,
    /// Quiet turns of each direction, toward the relay and from it.
    quiet: [[u8; 2]; 2],
    /// How long each direction hardly moved and had no room ([`strike`]).
    stuck: [u8; 2],
}

impl Stretch {
    pub(super) fn new(windows: [Option<Window>; 2]) -> Self {
        Self {
            windows,
            carried: [0; 2],
            at: Instant::now(),
            quiet: [[0; 2]; 2],
            stuck: [0; 2],
        }
    }

    /// Without QUIC there is no window to size.
    #[cfg(not(feature = "quic-server"))]
    pub(super) fn turn(&mut self, _carried: [u64; 2], _flows: &[Flow; 2], _web: bool) -> bool {
        true
    }

    /// Sizes the windows to what crossed since the last turn, of `carried`
    /// from the dialer and from the listener; `web` when the dialer is a
    /// browser reaching a web share. `false` when the session
    /// holds up its connection and should end.
    #[cfg(feature = "quic-server")]
    pub(super) fn turn(&mut self, carried: [u64; 2], flows: &[Flow; 2], web: bool) -> bool {
        let elapsed = self.at.elapsed();
        // The first turn comes before either pump has run.
        if elapsed < LEAST {
            return true;
        }
        let from_when = self.at.into_std();
        self.at = Instant::now();
        for (from, flow) in flows.iter().enumerate() {
            let moved = carried[from].saturating_sub(self.carried[from]);
            self.carried[from] = carried[from];
            let (backlogged, blocked) = (flow.backlogged(), flow.blocked());
            let quiet = &mut self.quiet[from];
            let mut held_up = false;
            if let Some(source) = &mut self.windows[from] {
                source.read(moved, from_when);
                let need = if backlogged {
                    Some(if web { Need::Speed } else { Need::Room })
                } else {
                    fills(moved, elapsed, source.round_trip()).then_some(Need::Speed)
                };
                size(source, Way::Receive, need, &mut quiet[0]);
                held_up = backlogged
                    && blocked >= elapsed / 2
                    && trickles(moved, elapsed)
                    && !source.is_stretched(Way::Receive);
            }
            if let Some(sink) = &mut self.windows[1 - from] {
                let need = fills(moved, elapsed, sink.round_trip()).then_some(Need::Speed);
                size(sink, Way::Send, need, &mut quiet[1]);
            }
            self.stuck[from] = strike(self.stuck[from], held_up);
            if self.stuck[from] >= STUCK {
                return false;
            }
        }
        true
    }
}

/// Counts one more turn toward [`STUCK`], or away from it.
#[cfg(feature = "quic-server")]
const fn strike(stuck: u8, held_up: bool) -> u8 {
    if held_up {
        stuck.saturating_add(STRIKE)
    } else {
        stuck.saturating_sub(1)
    }
}

/// Gives a window what it needs, or takes it back after enough quiet turns.
#[cfg(feature = "quic-server")]
fn size(window: &mut Window, way: Way, need: Option<Need>, quiet: &mut u8) {
    match need {
        Some(need) => {
            window.stretch(way, need);
            *quiet = 0;
        }
        None if *quiet < QUIET => *quiet += 1,
        None => window.relax(way),
    }
}

/// Whether `moved` bytes in `elapsed` are next to nothing.
#[cfg(feature = "quic-server")]
fn trickles(moved: u64, elapsed: Duration) -> bool {
    u128::from(moved) * 1_000 / elapsed.as_millis().max(1) < TRICKLE
}

/// Whether `moved` bytes in `elapsed` keep at least half a session's window
/// in flight over `round_trip`, so a larger one may go faster.
#[cfg(feature = "quic-server")]
fn fills(moved: u64, elapsed: Duration, round_trip: Duration) -> bool {
    let in_flight = u128::from(moved) * round_trip.as_micros() / elapsed.as_micros().max(1);
    in_flight >= u128::from(SESSION / 2)
}

#[cfg(all(test, feature = "quic-server"))]
mod tests {
    use super::{Flow, STUCK, strike};
    use std::time::Duration;
    use tokio::time::sleep;

    /// Whether a session whose turns repeat `pattern` is ended in a while.
    fn ends(pattern: &[bool]) -> bool {
        let mut stuck = 0;
        pattern.iter().cycle().take(100).any(|held_up| {
            stuck = strike(stuck, *held_up);
            stuck >= STUCK
        })
    }

    #[test]
    fn a_quick_turn_now_and_then_does_not_save_a_stuck_session() {
        assert!(ends(&[true]));
        assert!(ends(&[true, true, true, false]));
        assert!(ends(&[true, false]));
        assert!(!ends(&[true, false, false]));
        assert!(!ends(&[false]));
    }

    #[tokio::test(start_paused = true)]
    async fn only_time_the_peer_took_counts_as_blocked() {
        let flow = Flow::default();
        // A wait on the relay's own limit beside a slow peer hides nothing.
        sleep(Duration::from_millis(100)).await;
        flow.write(sleep(Duration::from_millis(900))).await;
        assert_eq!(flow.blocked(), Duration::from_millis(900));
        sleep(Duration::from_secs(1)).await;
        assert_eq!(flow.blocked(), Duration::ZERO);
        // A write under way counts in each turn it spans, once.
        let write = flow.write(sleep(Duration::from_millis(2_500)));
        let turns = async {
            for _ in 0..2 {
                sleep(Duration::from_secs(1)).await;
                assert_eq!(flow.blocked(), Duration::from_secs(1));
            }
        };
        tokio::join!(write, turns);
        assert_eq!(flow.blocked(), Duration::from_millis(500));
    }
}
