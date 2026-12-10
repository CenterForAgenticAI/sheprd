//! How often, and how many at once, the machines this computer reaches are
//! synced, so a fleet of many computers stays a steady trickle of SSH
//! commands rather than a burst for every change.
//!
//! - At most [`MAX_RUNNING`] syncs run at once; the rest wait their turn,
//!   first contacts and changes before refreshes, the longest unsynced first.
//! - A change goes at once to at most [`PUSH_FANOUT`] fleet computers, which
//!   pass it on the same way when their own Sheprd runs, and to every
//!   machine that does not pass it on: Sheprd hosts and plain hosts. Every
//!   machine still gets it within its refresh, so a computer missed by the
//!   spread hears of it then. Removals also travel between daemons
//!   (`fleet::removals`), so they never wait for this.
//! - A machine that could not be asked is tried again after
//!   [`RETRY_FIRST`], doubling to [`RETRY_LAST`]; refreshes and retries are
//!   spread per machine ([`crate::stagger`]) so computers started together
//!   fall apart.

use std::time::{Duration, Instant};

/// How often a machine in the fleet is synced when nothing changed.
pub(super) const REFRESH: Duration = Duration::from_secs(600);
/// Most syncs this computer runs at once.
pub(super) const MAX_RUNNING: usize = 4;
/// Fleet computers a change is pushed to at once.
pub(super) const PUSH_FANOUT: usize = 3;
/// The first wait before a machine that could not be asked is tried again.
pub(super) const RETRY_FIRST: Duration = Duration::from_secs(30);
/// The longest wait before a machine that could not be asked is tried again.
pub(super) const RETRY_LAST: Duration = Duration::from_secs(3600);

/// Why a machine is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Due {
    /// Never asked, or this computer's log moved since it was synced.
    Change,
    /// Its refresh or retry came round.
    Refresh,
}

/// How long after the last attempt `id` is tried again, after `failures`
/// failures in a row.
pub(super) fn backoff(id: &str, failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    let wait = RETRY_FIRST.saturating_mul(1 << doublings).min(RETRY_LAST);
    crate::stagger::period(&(id, failures), wait)
}

/// How long after the last sync `id` is refreshed.
pub(super) fn refresh(id: &str) -> Duration {
    crate::stagger::period(&id, REFRESH)
}

/// A machine that is due.
#[derive(Debug)]
pub(super) struct Candidate<T> {
    pub(super) item: T,
    pub(super) due: Due,
    pub(super) last: Option<Instant>,
    /// A fleet computer, whose Sheprd passes a change on.
    pub(super) spreads: bool,
}

/// The due machines to sync now, given `running` syncs already running and
/// `pushed` fleet computers already told of this computer's current heads,
/// which it counts up.
pub(super) fn pick<T>(
    mut candidates: Vec<Candidate<T>>,
    running: usize,
    pushed: &mut usize,
) -> Vec<T> {
    candidates.sort_by_key(|candidate| (candidate.due, candidate.last));
    let mut slots = MAX_RUNNING.saturating_sub(running);
    let mut picked = Vec::new();
    for candidate in candidates {
        if slots == 0 {
            break;
        }
        if candidate.due == Due::Change && candidate.spreads && candidate.last.is_some() {
            if *pushed >= PUSH_FANOUT {
                continue;
            }
            *pushed += 1;
        }
        slots -= 1;
        picked.push(candidate.item);
    }
    picked
}
