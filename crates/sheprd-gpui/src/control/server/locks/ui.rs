//! Read-only UI lock summaries for tab badges and direct user-initiated
//! force-unlock operations for the Lock Inspector popover.

use super::engine::{LockTable, OwnerKey};
use crate::control::protocol::locks::{LockEntry, LockOwnerInfo, LockWaiterInfo};
use std::{sync::atomic::Ordering, time::Instant};

/// Snapshot of locks held by, and waited on by, a single tab's panes/terminals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TabLockSummary {
    pub held: Vec<LockEntry>,
    pub waiting: Vec<LockWaiterInfo>,
}

impl TabLockSummary {
    pub(crate) fn is_empty(&self) -> bool {
        self.held.is_empty() && self.waiting.is_empty()
    }

    pub(crate) fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }
}

fn owner_matches_tab(
    owner: &OwnerKey,
    daemon: Option<&str>,
    panes: &[&str],
    terminals: &[&str],
) -> bool {
    let daemon_matches =
        daemon.is_none() || owner.daemon.is_none() || owner.daemon.as_deref() == daemon;
    (daemon_matches
        && owner
            .pane
            .as_deref()
            .is_some_and(|pane| panes.contains(&pane)))
        || owner
            .terminal
            .as_deref()
            .is_some_and(|terminal| terminals.contains(&terminal))
}

impl LockTable {
    /// Pure read of locks held by and waited on by a tab's panes/terminals.
    /// Safe to call during GPUI `render`.
    pub(crate) fn tab_summary(
        &self,
        daemon: Option<&str>,
        panes: &[&str],
        terminals: &[&str],
        now: Instant,
    ) -> TabLockSummary {
        if panes.is_empty() && terminals.is_empty() {
            return TabLockSummary::default();
        }
        let held = self
            .locks
            .iter()
            .filter(|lock| {
                lock.expires_at > now && owner_matches_tab(&lock.owner, daemon, panes, terminals)
            })
            .map(|lock| lock.to_entry(now))
            .collect();
        let waiting = self
            .waiters
            .iter()
            .filter(|w| {
                w.alive.load(Ordering::Acquire)
                    && owner_matches_tab(&w.owner, daemon, panes, terminals)
            })
            .map(|w| LockWaiterInfo {
                endpoint: w.endpoint.clone(),
                owner: w.owner.to_info(&w.owner_meta),
                paths: w.paths.iter().map(|p| p.as_str().to_owned()).collect(),
                waiting_seconds: now.saturating_duration_since(w.since).as_secs(),
                blocked_by: w
                    .blocked_by
                    .iter()
                    .map(|key| self.owner_info(key))
                    .collect(),
            })
            .collect();
        TabLockSummary { held, waiting }
    }

    /// Active locks held by *other* owners that block any active waiter in this tab.
    pub(crate) fn locks_blocking_tab(
        &self,
        daemon: Option<&str>,
        panes: &[&str],
        terminals: &[&str],
        now: Instant,
    ) -> Vec<LockEntry> {
        if panes.is_empty() && terminals.is_empty() {
            return Vec::new();
        }
        let tab_waiters: Vec<_> = self
            .waiters
            .iter()
            .filter(|w| {
                w.alive.load(Ordering::Acquire)
                    && owner_matches_tab(&w.owner, daemon, panes, terminals)
            })
            .collect();
        if tab_waiters.is_empty() {
            return Vec::new();
        }
        self.locks
            .iter()
            .filter(|lock| {
                lock.expires_at > now
                    && !owner_matches_tab(&lock.owner, daemon, panes, terminals)
                    && tab_waiters.iter().any(|w| {
                        w.endpoint == lock.endpoint
                            && w.paths.iter().any(|wp| wp.conflicts_with(&lock.path))
                    })
            })
            .map(|lock| lock.to_entry(now))
            .collect()
    }

    /// Breaks one exact lock by `(endpoint, path)`, initiated directly by the
    /// user from the app UI.
    pub(crate) fn force_unlock_entry(&mut self, endpoint: &str, path: &str, now: Instant) -> bool {
        let before = self.locks.len();
        self.locks
            .retain(|lock| !(lock.endpoint == endpoint && lock.path.as_str() == path));
        if self.locks.len() != before {
            self.push_event(path.to_owned(), "force-unlocked (UI)");
            self.refresh_waiter_edges(now);
            true
        } else {
            false
        }
    }

    /// Breaks a batch of locks by `(endpoint, path)`, initiated directly by the
    /// user from the app UI.
    pub(crate) fn force_unlock_entries(
        &mut self,
        targets: &[(String, String)],
        now: Instant,
    ) -> usize {
        let mut removed = 0usize;
        for (endpoint, path) in targets {
            if self.force_unlock_entry(endpoint, path, now) {
                removed += 1;
            }
        }
        removed
    }

    fn owner_info(&self, key: &OwnerKey) -> LockOwnerInfo {
        let meta = self
            .locks
            .iter()
            .find(|l| l.owner == *key)
            .map(|l| &l.owner_meta)
            .or_else(|| {
                self.waiters
                    .iter()
                    .find(|w| w.owner == *key)
                    .map(|w| &w.owner_meta)
            })
            .cloned()
            .unwrap_or_default();
        key.to_info(&meta)
    }
}

#[cfg(test)]
mod tests;
