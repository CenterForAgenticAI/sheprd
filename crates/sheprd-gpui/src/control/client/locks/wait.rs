//! Timing for a single CLI lock claim, including all its server-side waits.
use crate::control::protocol::locks::CLAIM_PROGRESS_SECONDS;
use std::time::{Duration, Instant};

const PROGRESS: Duration = Duration::from_secs(CLAIM_PROGRESS_SECONDS);
const MIN_INTERVAL: Duration = Duration::from_millis(100);
const MAX_INTERVAL: Duration = Duration::from_millis(800);

pub(super) struct Wait {
    deadline: Instant,
    next_progress: Instant,
    interval: Duration,
}

impl Wait {
    pub(super) fn new(start: Instant, seconds: u64) -> Self {
        Self {
            deadline: start + Duration::from_secs(seconds),
            next_progress: start,
            interval: MIN_INTERVAL,
        }
    }

    /// Zero means an explicit no-wait claim without an admission deadline.
    /// A timed retry must still have at least one whole second on the wire.
    pub(super) fn chunk(&self, now: Instant) -> Option<u64> {
        let seconds = self
            .deadline
            .saturating_duration_since(now)
            .min(PROGRESS)
            .as_secs();
        (seconds > 0).then_some(seconds)
    }

    pub(super) fn progress_due(&mut self, now: Instant) -> bool {
        if now < self.next_progress {
            return false;
        }
        self.next_progress = now + PROGRESS;
        true
    }

    /// A full queue returns Busy immediately, while a holder normally costs
    /// the whole chunk. Count time already spent so parked claims can rejoin
    /// the wait queue immediately, within the server's sequence grace period.
    pub(super) fn retry_delay(&mut self, sent: Instant, now: Instant) -> Duration {
        let elapsed = now.saturating_duration_since(sent);
        if elapsed >= self.interval {
            self.interval = MIN_INTERVAL;
            return Duration::ZERO;
        }
        // Stagger simultaneous CLI processes by up to one UI tick.
        let offset = Duration::from_millis(u64::from(std::process::id() % 50));
        let delay = self.interval + offset - elapsed;
        self.interval = (self.interval * 2).min(MAX_INTERVAL);
        delay.min(self.deadline.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use crate::control::client::locks::wait::{Duration, Instant, Wait};

    #[test]
    fn immediate_refusals_are_paced_and_progress_is_bounded() {
        let start = Instant::now();
        let mut wait = Wait::new(start, 60);
        let mut now = start;
        let mut calls = 0;
        let mut reports = 0;
        while wait.chunk(now).is_some() {
            calls += 1;
            reports += usize::from(wait.progress_due(now));
            let delay = wait.retry_delay(now, now);
            assert!(!delay.is_zero() && delay <= Duration::from_millis(850));
            now += delay;
        }
        assert!(now > start + Duration::from_secs(59));
        assert!(now <= start + Duration::from_secs(60));
        assert!(calls <= 80);
        assert!(reports <= 12);
    }

    #[test]
    fn a_parked_claim_rejoins_immediately_and_never_rounds_up() {
        let start = Instant::now();
        let mut wait = Wait::new(start, 7);
        assert_eq!(wait.chunk(start), Some(5));
        let answered = start + Duration::from_millis(5010);
        assert_eq!(wait.retry_delay(start, answered), Duration::ZERO);
        assert_eq!(wait.chunk(answered), Some(1));
        let last = start + Duration::from_millis(6990);
        assert_eq!(wait.chunk(start + Duration::from_secs(6)), Some(1));
        assert_eq!(wait.chunk(last), None);
        assert_eq!(wait.retry_delay(last, last), Duration::from_millis(10));
        assert_eq!(wait.chunk(start + Duration::from_secs(7)), None);
        assert_eq!(wait.chunk(start + Duration::from_secs(8)), None);
    }
}
