//! Watches and updates host-side worktree-scoped agent review reports so every
//! chat tab open in the same worktree merges them into its Review issues rail
//! section in real time.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use sheprd_chat_protocol::{
    Change, Rejection, ReviewStatus, WorktreeReviewReport,
    worktree_rail::resolve_worktree_root,
    worktree_reviews::{self, Fingerprint, StoreError},
};

use crate::session::{Session, Update};

/// Matches `worktree_rail::POLL_INTERVAL`.
pub(super) const POLL_INTERVAL: Duration = Duration::from_millis(500);

pub(super) struct Watcher {
    base: Option<PathBuf>,
    root: PathBuf,
    fingerprint: Fingerprint,
    next_poll: Option<Instant>,
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

impl Watcher {
    pub(super) fn disabled(cwd: &Path) -> Self {
        Self {
            base: None,
            root: cwd.to_path_buf(),
            fingerprint: Fingerprint::default(),
            next_poll: None,
        }
    }

    pub(super) fn enable(
        &mut self,
        base: PathBuf,
        cwd: &Path,
        now: Instant,
    ) -> Vec<WorktreeReviewReport> {
        let root = resolve_worktree_root(cwd);
        let fingerprint = worktree_reviews::fingerprint_in(&base, &root);
        let reports = worktree_reviews::list_in(&base, &root).unwrap_or_default();
        self.base = Some(base);
        self.root = root;
        self.fingerprint = fingerprint;
        self.next_poll = Some(now + POLL_INTERVAL);
        reports
    }

    pub(super) fn next_tick(&self) -> Option<Instant> {
        self.next_poll
    }

    pub(super) fn reload(&mut self) -> Option<Vec<WorktreeReviewReport>> {
        let base = self.base.as_ref()?;
        self.fingerprint = worktree_reviews::fingerprint_in(base, &self.root);
        Some(worktree_reviews::list_in(base, &self.root).unwrap_or_default())
    }

    pub(super) fn poll(&mut self, now: Instant) -> Option<Vec<WorktreeReviewReport>> {
        let base = self.base.as_ref()?;
        if self.next_poll.is_some_and(|due| now < due) {
            return None;
        }
        self.next_poll = Some(now + POLL_INTERVAL);
        let fp = worktree_reviews::fingerprint_in(base, &self.root);
        if fp == self.fingerprint {
            return None;
        }
        self.fingerprint = fp;
        Some(worktree_reviews::list_in(base, &self.root).unwrap_or_default())
    }

    pub(super) fn upsert(
        &mut self,
        report: &WorktreeReviewReport,
    ) -> Result<Vec<WorktreeReviewReport>, Rejection> {
        report.validate().map_err(|_| Rejection::InvalidReview)?;
        let Some(base) = self.base.as_ref() else {
            return Err(Rejection::Other);
        };
        match worktree_reviews::upsert_in(base, &self.root, report) {
            Ok(()) => {
                self.fingerprint = worktree_reviews::fingerprint_in(base, &self.root);
                Ok(worktree_reviews::list_in(base, &self.root).unwrap_or_default())
            }
            Err(StoreError::Invalid(_)) => Err(Rejection::InvalidReview),
            Err(StoreError::Limit) => Err(Rejection::TooManyReviews),
            Err(_) => Err(Rejection::Other),
        }
    }

    pub(super) fn set_status(
        &mut self,
        report_id: &str,
        finding_id: &str,
        status: ReviewStatus,
    ) -> Result<Vec<WorktreeReviewReport>, Rejection> {
        let Some(base) = self.base.as_ref() else {
            return Err(Rejection::Other);
        };
        match worktree_reviews::set_finding_status_in(
            base,
            &self.root,
            report_id,
            finding_id,
            status,
            Some(unix_now()),
        ) {
            Ok(true) => {
                self.fingerprint = worktree_reviews::fingerprint_in(base, &self.root);
                Ok(worktree_reviews::list_in(base, &self.root).unwrap_or_default())
            }
            Ok(false) => Err(Rejection::UnknownReview),
            Err(StoreError::Invalid(_)) => Err(Rejection::InvalidReview),
            Err(_) => Err(Rejection::Other),
        }
    }

    pub(super) fn remove(&mut self, id: &str) -> Result<Vec<WorktreeReviewReport>, Rejection> {
        let Some(base) = self.base.as_ref() else {
            return Err(Rejection::Other);
        };
        match worktree_reviews::remove_in(base, &self.root, id) {
            Ok(_) => {
                self.fingerprint = worktree_reviews::fingerprint_in(base, &self.root);
                Ok(worktree_reviews::list_in(base, &self.root).unwrap_or_default())
            }
            Err(StoreError::Invalid(_)) => Err(Rejection::InvalidReview),
            Err(_) => Err(Rejection::Other),
        }
    }
}

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn keep_worktree_reviews(&mut self, dir: PathBuf) {
        let reports = self
            .worktree_reviews
            .enable(dir, &self.config.cwd, Instant::now());
        if reports != self.transcript.worktree_reviews {
            self.emit(Change::WorktreeReviews { reports });
        }
    }

    pub(super) fn poll_worktree_rail(&mut self, now: Instant) {
        if let Some(panels) = self.worktree_rail.poll(now)
            && panels != self.transcript.worktree_rail_panels
        {
            self.emit(Change::WorktreeRailPanels { panels });
        }
        if let Some(reports) = self.worktree_reviews.poll(now)
            && reports != self.transcript.worktree_reviews
        {
            self.emit(Change::WorktreeReviews { reports });
        }
    }

    pub(super) fn upsert_worktree_review(
        &mut self,
        report: WorktreeReviewReport,
    ) -> Result<(), Rejection> {
        let reports = self.worktree_reviews.upsert(&report)?;
        if reports != self.transcript.worktree_reviews {
            self.emit(Change::WorktreeReviews { reports });
        }
        Ok(())
    }

    pub(super) fn set_worktree_review_status(
        &mut self,
        report_id: &str,
        finding_id: &str,
        status: ReviewStatus,
    ) -> Result<(), Rejection> {
        let reports = self
            .worktree_reviews
            .set_status(report_id, finding_id, status)?;
        if reports != self.transcript.worktree_reviews {
            self.emit(Change::WorktreeReviews { reports });
        }
        Ok(())
    }

    pub(super) fn remove_worktree_review(&mut self, id: &str) -> Result<(), Rejection> {
        let reports = self.worktree_reviews.remove(id)?;
        if reports != self.transcript.worktree_reviews {
            self.emit(Change::WorktreeReviews { reports });
        }
        Ok(())
    }
}
