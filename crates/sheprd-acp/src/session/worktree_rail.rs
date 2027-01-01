//! Watches and updates host-side worktree-scoped right-sidebar panels so every
//! chat tab open in the same worktree sees automation progress bars and agent
//! findings in real time.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    Change, Rejection, WorktreeRailPanel,
    worktree_rail::{self, Error as StoreError, Fingerprint},
};

use crate::session::{Session, Update};

/// How often a session checks the worktree rail directory for changes made by
/// automations or sibling chat tabs.
pub(super) const POLL_INTERVAL: Duration = Duration::from_millis(500);

pub(super) struct Watcher {
    base: Option<PathBuf>,
    root: PathBuf,
    fingerprint: Fingerprint,
    next_poll: Option<Instant>,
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

    /// Enables watching `base` for `cwd`'s resolved worktree root and returns
    /// the panels already stored there.
    fn enable(&mut self, base: PathBuf, cwd: &Path, now: Instant) -> Vec<WorktreeRailPanel> {
        let root = worktree_rail::resolve_worktree_root(cwd);
        let fingerprint = worktree_rail::fingerprint_in(&base, &root);
        let panels = worktree_rail::list_in(&base, &root).unwrap_or_default();
        self.base = Some(base);
        self.root = root;
        self.fingerprint = fingerprint;
        self.next_poll = Some(now + POLL_INTERVAL);
        panels
    }

    pub(super) fn next_tick(&self) -> Option<Instant> {
        self.next_poll
    }

    /// Reloads panels unconditionally from disk (refreshing the watcher's
    /// fingerprint), used when the session replaces its transcript on agent
    /// switch or restart.
    pub(super) fn reload(&mut self) -> Option<Vec<WorktreeRailPanel>> {
        let base = self.base.as_ref()?;
        self.fingerprint = worktree_rail::fingerprint_in(base, &self.root);
        Some(worktree_rail::list_in(base, &self.root).unwrap_or_default())
    }

    /// Checks for directory changes when due; returns `Some(panels)` only when
    /// the directory fingerprint changed since the last check.
    pub(super) fn poll(&mut self, now: Instant) -> Option<Vec<WorktreeRailPanel>> {
        let base = self.base.as_ref()?;
        if self.next_poll.is_some_and(|due| now < due) {
            return None;
        }
        self.next_poll = Some(now + POLL_INTERVAL);
        let fp = worktree_rail::fingerprint_in(base, &self.root);
        if fp == self.fingerprint {
            return None;
        }
        self.fingerprint = fp;
        Some(worktree_rail::list_in(base, &self.root).unwrap_or_default())
    }

    /// Writes `panel` into this worktree's shared store and returns the full
    /// refreshed panel list.
    pub(super) fn upsert(
        &mut self,
        panel: &WorktreeRailPanel,
    ) -> Result<Vec<WorktreeRailPanel>, Rejection> {
        panel.validate().map_err(|_| Rejection::InvalidRailPanel)?;
        let Some(base) = self.base.as_ref() else {
            return Err(Rejection::Other);
        };
        match worktree_rail::upsert_in(base, &self.root, panel) {
            Ok(()) => {
                self.fingerprint = worktree_rail::fingerprint_in(base, &self.root);
                Ok(worktree_rail::list_in(base, &self.root).unwrap_or_default())
            }
            Err(StoreError::InvalidPanel(_)) => Err(Rejection::InvalidRailPanel),
            Err(StoreError::Limit) => Err(Rejection::TooManyRailPanels),
            Err(_) => Err(Rejection::Other),
        }
    }

    /// Removes `id` from this worktree's shared store and returns the full
    /// refreshed panel list.
    pub(super) fn remove(&mut self, id: &str) -> Result<Vec<WorktreeRailPanel>, Rejection> {
        if !sheprd_chat_protocol::rail::valid_id(id) {
            return Err(Rejection::InvalidRailPanel);
        }
        let Some(base) = self.base.as_ref() else {
            return Err(Rejection::Other);
        };
        match worktree_rail::remove_in(base, &self.root, id) {
            Ok(_) => {
                self.fingerprint = worktree_rail::fingerprint_in(base, &self.root);
                Ok(worktree_rail::list_in(base, &self.root).unwrap_or_default())
            }
            Err(StoreError::InvalidPanel(_)) => Err(Rejection::InvalidRailPanel),
            Err(_) => Err(Rejection::Other),
        }
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Loads and watches worktree-scoped right-sidebar panels stored under `dir`.
    pub(crate) fn keep_worktree_rail(&mut self, dir: PathBuf) {
        self.watches
            .follow_nudges(&sheprd_chat_protocol::nudge::dir_beside(&dir));
        let reviews_dir = sheprd_chat_protocol::worktree_reviews::dir_beside(&dir);
        let panels = self
            .worktree_rail
            .enable(dir, &self.config.cwd, Instant::now());
        if panels != self.transcript.worktree_rail_panels {
            self.emit(Change::WorktreeRailPanels { panels });
        }
        self.keep_worktree_reviews(reviews_dir);
    }

    pub(super) fn upsert_worktree_rail_panel(
        &mut self,
        panel: WorktreeRailPanel,
    ) -> Result<(), Rejection> {
        let panels = self.worktree_rail.upsert(&panel)?;
        if panels != self.transcript.worktree_rail_panels {
            self.emit(Change::WorktreeRailPanels { panels });
        }
        Ok(())
    }

    pub(super) fn remove_worktree_rail_panel(&mut self, id: &str) -> Result<(), Rejection> {
        let panels = self.worktree_rail.remove(id)?;
        if panels != self.transcript.worktree_rail_panels {
            self.emit(Change::WorktreeRailPanels { panels });
        }
        Ok(())
    }
}
