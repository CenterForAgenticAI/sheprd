//! Self-healing watcher state for the desktop supervisor of
//! `sheprd-remote-control`. Tracks consecutive missed status polls, ignores
//! brief startup settling after a service change, and schedules automatic
//! restarts with bounded exponential backoff while remote control is enabled.

use std::time::{Duration, Instant};

/// Consecutive failed polls before restarting the daemon automatically.
pub(super) const MISSES_BEFORE_HEAL: u32 = 2;
/// How long after a successful start or restart missed polls are ignored while
/// the newly launched daemon binds its control socket.
pub(super) const START_GRACE: Duration = Duration::from_secs(5);
/// First wait between automatic restart attempts.
pub(super) const INITIAL_BACKOFF: Duration = Duration::from_secs(5);
/// Longest wait between automatic restart attempts.
pub(super) const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Why a service change ran, so the watcher knows whether a failure came from
/// a settings change or from its own automatic recovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReconcileKind {
    Config,
    ManualRestart,
    AutoHeal,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Watcher {
    /// Consecutive automatic restart attempts since the daemon last answered.
    attempts: u32,
    /// Ignore missed polls until this time after a start/restart succeeds.
    grace_until: Option<Instant>,
    /// Consecutive missed polls outside [`Self::grace_until`].
    misses: u32,
    /// Earliest time the next automatic restart may begin.
    next_at: Option<Instant>,
    /// Stopped until a manual Retry/Restart or config change (for example
    /// when the daemon binary is missing or a settings reconcile failed).
    paused: bool,
}

impl Watcher {
    /// The daemon answered `Status`: clear any outage and backoff state, while
    /// keeping `paused` intact until a manual retry/restart or config change
    /// clears a failed settings reconcile.
    pub(super) fn note_healthy(&mut self) {
        self.attempts = 0;
        self.grace_until = None;
        self.misses = 0;
        self.next_at = None;
    }

    /// Remote control is off or the app is quitting: clear all state.
    pub(super) fn note_off(&mut self) {
        self.reset();
    }

    /// Clears outage, backoff, and pause state (as on manual retry/restart or
    /// a settings change).
    pub(super) fn reset(&mut self) {
        self.attempts = 0;
        self.grace_until = None;
        self.misses = 0;
        self.next_at = None;
        self.paused = false;
    }

    /// Records a poll where the daemon did not answer.
    pub(super) fn note_miss(&mut self, now: Instant) {
        if self.grace_until.is_some_and(|until| now < until) {
            return;
        }
        self.misses = self.misses.saturating_add(1);
    }

    /// Whether the supervisor should start an automatic restart now.
    pub(super) fn should_heal(&self, now: Instant) -> bool {
        !self.paused
            && self.misses >= MISSES_BEFORE_HEAL
            && self.grace_until.is_none_or(|until| now >= until)
            && self.next_at.is_none_or(|at| now >= at)
    }

    /// Marks an automatic restart as starting now and returns its 1-based
    /// attempt number for logging.
    pub(super) fn begin_heal(&mut self, now: Instant) -> u32 {
        self.attempts = self.attempts.saturating_add(1);
        self.misses = 0;
        self.next_at = Some(now + backoff(self.attempts));
        self.attempts
    }

    /// Updates watcher state after a service change finishes.
    pub(super) fn note_reconciled(
        &mut self,
        ok: bool,
        kind: ReconcileKind,
        program_missing: bool,
        now: Instant,
    ) {
        self.misses = 0;
        if ok {
            self.paused = false;
            self.grace_until = Some(now + START_GRACE);
            match kind {
                ReconcileKind::Config | ReconcileKind::ManualRestart => {
                    self.attempts = 0;
                    self.next_at = None;
                }
                ReconcileKind::AutoHeal => {
                    self.next_at = Some(now + backoff(self.attempts.max(1)));
                }
            }
            return;
        }
        self.grace_until = None;
        if kind == ReconcileKind::Config || program_missing {
            self.paused = true;
            return;
        }
        self.next_at = Some(now + backoff(self.attempts.max(1)));
    }
}

/// Exponential backoff for 1-based `attempt`, doubling from
/// [`INITIAL_BACKOFF`] up to [`MAX_BACKOFF`].
pub(super) fn backoff(attempt: u32) -> Duration {
    let shift = attempt.saturating_sub(1).min(16);
    let factor = 1_u32.checked_shl(shift).unwrap_or(u32::MAX);
    INITIAL_BACKOFF.saturating_mul(factor).min(MAX_BACKOFF)
}

#[cfg(test)]
mod tests;
