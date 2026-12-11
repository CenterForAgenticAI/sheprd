//! The commits an `on_commit` trigger fired on (kind `commit:<trigger>`) and
//! the last one a run of it completed on (kind `reviewed:<trigger>`), kept as
//! dispatches so they survive a daemon restart: item the space's checkout,
//! fingerprint the commit.

use super::Store;
use crate::Result;
use rusqlite::{OptionalExtension, params};

fn kind(trigger: usize) -> String {
    format!("commit:{trigger}")
}

fn reviewed_kind(trigger: usize) -> String {
    format!("reviewed:{trigger}")
}

impl Store {
    /// The commit trigger `trigger` of `script` last fired on in `space`.
    pub fn fired_commit(
        &self,
        script: &str,
        trigger: usize,
        space: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row(
                "SELECT fingerprint FROM dispatches
                 WHERE script = ?1 AND kind = ?2 AND item_key = ?3
                 ORDER BY dispatched_at DESC, rowid DESC LIMIT 1",
                params![script, kind(trigger), space],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The last commit a run of trigger `trigger` of `script` completed on
    /// in `space`: where the next review starts. Kept apart from the commits
    /// it fired on, so a failed run leaves its commit to the next review.
    pub fn reviewed_commit(
        &self,
        script: &str,
        trigger: usize,
        space: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row(
                "SELECT fingerprint FROM dispatches
                 WHERE script = ?1 AND kind = ?2 AND item_key = ?3
                 ORDER BY dispatched_at DESC, rowid DESC LIMIT 1",
                params![script, reviewed_kind(trigger), space],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Records that a run of trigger `trigger` of `script` completed on `sha`
    /// in `space`.
    pub fn record_reviewed_commit(
        &self,
        script: &str,
        trigger: usize,
        space: &str,
        sha: &str,
        now: i64,
    ) -> Result<()> {
        self.record_dispatch(script, &reviewed_kind(trigger), space, sha, None, now)
    }

    /// Records that trigger `trigger` of `script` fired on `sha` in `space`.
    pub fn record_fired_commit(
        &self,
        script: &str,
        trigger: usize,
        space: &str,
        sha: &str,
        now: i64,
    ) -> Result<()> {
        self.record_dispatch(script, &kind(trigger), space, sha, None, now)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_commit_per_space_and_trigger() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        assert_eq!(store.fired_commit("s", 0, "/w").unwrap(), None);
        store.record_fired_commit("s", 0, "/w", "aaa", 10).unwrap();
        store.record_fired_commit("s", 0, "/w", "bbb", 20).unwrap();
        store.record_fired_commit("s", 1, "/w", "ccc", 30).unwrap();
        store.record_fired_commit("s", 0, "/x", "ddd", 30).unwrap();
        assert_eq!(
            store.fired_commit("s", 0, "/w").unwrap().as_deref(),
            Some("bbb")
        );
        assert_eq!(
            store.fired_commit("s", 1, "/w").unwrap().as_deref(),
            Some("ccc")
        );
        // Firing is not reviewing: only a completed run moves the start.
        assert_eq!(store.reviewed_commit("s", 0, "/w").unwrap(), None);
        store
            .record_reviewed_commit("s", 0, "/w", "aaa", 50)
            .unwrap();
        assert_eq!(
            store.reviewed_commit("s", 0, "/w").unwrap().as_deref(),
            Some("aaa")
        );
        // Going back to an earlier commit is a new firing of it.
        store.record_fired_commit("s", 0, "/w", "aaa", 40).unwrap();
        assert_eq!(
            store.fired_commit("s", 0, "/w").unwrap().as_deref(),
            Some("aaa")
        );
    }
}
