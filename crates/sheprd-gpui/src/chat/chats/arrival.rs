//! What a chat on another machine is waiting for, and how far along it is,
//! so a slow connection never looks like a broken one: the step it is at,
//! the bytes of what is arriving, and how long nothing has.

use super::super::{Error, MAX_FAILURES, link::Reading};
use super::{ChatPane, LOCAL_LOADING_GRACE};
use std::time::{Duration, Instant};

/// How long nothing arrives before the wait says so.
const QUIET: Duration = Duration::from_secs(5);
/// The smallest frame worth measuring: a greeting or a line of text is not.
const MEASURED: u64 = 32 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// No byte came back yet.
    Reaching,
    /// The host's shared connection has no room for this chat yet.
    Queued,
    /// The last attempt failed, and another follows.
    Retrying,
    /// The program answered; what was asked is not here yet.
    Waiting,
    Receiving {
        received: u64,
        total: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stage {
    pub(crate) step: Step,
    /// The seconds since anything arrived, once that is long.
    pub(crate) quiet: Option<u64>,
}

#[derive(Debug, Default)]
pub(crate) struct Arrival {
    bytes: u64,
    /// When something last arrived, or the wait began; `None` while the
    /// chat waits for nothing.
    moved: Option<Instant>,
    /// The last attempt ended for want of room, not for a fault.
    queued: bool,
    stage: Option<Stage>,
    /// This window just started the chat's program, which may not listen yet.
    starts: bool,
}

impl Arrival {
    /// Notes whether this window just started the chat's program itself.
    pub(super) fn set_starts(&mut self, starts: bool) {
        self.starts = starts;
    }

    pub(super) fn is_start(&self) -> bool {
        self.starts
    }

    /// What the wait shows, or `None` while there is none.
    pub(crate) fn stage(&self) -> Option<Stage> {
        self.stage
    }

    pub(super) fn failed(&mut self, error: &Error) {
        self.queued = matches!(error, Error::NoSharedLogin);
    }

    /// Notes what the connection has `read` at `now`, or that there is none.
    /// Whether what shows changed.
    fn follow(&mut self, now: Instant, read: Option<Reading>) -> bool {
        let bytes = read.map_or(0, |read| read.bytes);
        let arrived = bytes != self.bytes && bytes > 0;
        self.bytes = bytes;
        if arrived {
            self.moved = Some(now);
        }
        let moved = *self.moved.get_or_insert(now);
        let step = match read {
            None if self.queued => Step::Queued,
            None => Step::Retrying,
            Some(read) if read.bytes == 0 => Step::Reaching,
            Some(read) if read.total >= MEASURED => {
                // A percent at a time, so a fast link does not redraw for
                // every packet.
                let grain = (read.total / 100).max(1);
                Step::Receiving {
                    received: read.received / grain * grain,
                    total: read.total,
                }
            }
            Some(_) => Step::Waiting,
        };
        let quiet = now.saturating_duration_since(moved);
        let stage = Stage {
            step,
            quiet: (quiet >= QUIET).then_some(quiet.as_secs()),
        };
        self.stage.replace(stage) != Some(stage)
    }

    fn done(&mut self) -> bool {
        self.moved = None;
        self.stage.take().is_some()
    }
}

impl ChatPane {
    /// Counts as connected, or not, without a program to connect to.
    #[cfg(test)]
    pub(crate) fn connected_for_test(&mut self, connected: bool) {
        self.preview = connected;
    }

    /// Whether this chat's first transcript is still on its way.
    /// Visual only: input stays with the original pane until `available`.
    /// Local `herdr-acp` chats wait out [`LOCAL_LOADING_GRACE`] so instant
    /// local attaches never flash; remote chats and observed agents show
    /// immediately. One this window just started keeps showing it while its program
    /// starts ([`Self::starting`]). A remote chat keeps showing it between attempts, until
    /// it gives up: over a slow relay the first ones often fail.
    pub(crate) fn loading_at(&self, now: Instant) -> bool {
        if self.session.synced() || self.permanent {
            return false;
        }
        if self.starting(now) {
            return self.past_loading_grace(now);
        }
        let remote = !self.target.is_local();
        if self.failures > 0 {
            return remote
                && self.target.existing.is_none()
                && (self.arrival.queued || self.failures < MAX_FAILURES);
        }
        // The helper lookup leaves no link yet, but no failed attempt either.
        let connected = self.link.is_some()
            || self.cache_pending()
            || (self.generation > 0 && self.retry_at.is_none());
        #[cfg(feature = "integration-test")]
        let connected = connected || self.preview;
        if !connected {
            return false;
        }
        if self.target.existing.is_some() || remote {
            return true;
        }
        self.past_loading_grace(now)
    }

    /// Whether a new local chat is still inside [`LOCAL_LOADING_GRACE`]:
    /// too early to say it is loading, and its terminal is not what was
    /// asked for either.
    pub(crate) fn settling_at(&self, now: Instant) -> bool {
        self.starting(now) && !self.past_loading_grace(now)
    }

    fn past_loading_grace(&self, now: Instant) -> bool {
        self.loading_since
            .is_some_and(|since| now.saturating_duration_since(since) >= LOCAL_LOADING_GRACE)
    }

    /// Starts [`LOCAL_LOADING_GRACE`] again at `now`: one ahead of the clock
    /// keeps a test's draws inside it, however slow the machine.
    #[cfg(test)]
    pub(crate) fn restart_loading_grace(&mut self, now: Instant) {
        self.loading_since = Some(now);
    }

    pub(crate) fn loading(&self) -> bool {
        self.loading_at(Instant::now())
    }

    /// Follows what a remote chat on screen waits for: its conversation, or
    /// pictures of it. Whether what shows changed.
    pub(super) fn follow_arrival(&mut self, now: Instant, shown: bool) -> bool {
        let waits = shown
            && !self.target.is_local()
            && (self.loading_at(now) || self.session.media_in_flight() > 0);
        if !waits {
            return self.arrival.done();
        }
        // Before the first attempt ends, looking the program up counts as
        // reaching for it.
        let read = match &self.link {
            Some((_, link)) => Some(link.reading()),
            None if self.failures == 0 => Some(Reading::default()),
            None => None,
        };
        self.arrival.follow(now, read)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn read(bytes: u64, received: u64, total: u64) -> Option<Reading> {
        Some(Reading {
            bytes,
            received,
            total,
        })
    }

    #[test]
    fn each_step_follows_what_the_connection_reads() {
        let mut arrival = Arrival::default();
        let now = Instant::now();
        let mut step = |read| {
            arrival.follow(now, read);
            arrival.stage().unwrap().step
        };
        assert_eq!(step(read(0, 0, 0)), Step::Reaching);
        assert_eq!(step(read(400, 0, 0)), Step::Waiting);
        assert_eq!(step(read(500, 10, 900)), Step::Waiting, "a small frame");
        assert_eq!(
            step(read(60_000, 50_500, 100_000)),
            Step::Receiving {
                received: 50_000,
                total: 100_000
            }
        );
        assert_eq!(step(None), Step::Retrying);
    }

    #[test]
    fn silence_is_counted_and_ends_when_something_arrives() {
        let mut arrival = Arrival::default();
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        assert!(arrival.follow(start, read(0, 0, 0)));
        assert!(!arrival.follow(after(4), read(0, 0, 0)), "nothing new");
        assert!(arrival.follow(after(6), read(0, 0, 0)));
        assert_eq!(arrival.stage().unwrap().quiet, Some(6));
        // Another attempt is still silence.
        assert!(arrival.follow(after(8), None));
        assert!(arrival.follow(after(9), read(0, 0, 0)));
        assert_eq!(arrival.stage().unwrap().quiet, Some(9));
        assert!(arrival.follow(after(10), read(300, 0, 0)));
        assert_eq!(arrival.stage().unwrap().quiet, None);
        assert!(arrival.done());
        assert_eq!(arrival.stage(), None);
    }
}
