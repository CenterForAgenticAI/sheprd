//! CI on the default branch for chats working on it: when a local chat's
//! checkout has the repository's default branch out, its rail shows the
//! checks of that branch's newest commit, running or finished, so a person
//! sees whether `main` is green without opening GitHub. Read in the
//! background, per checkout, more often while checks still run.

use crate::SheprdWindow;
use gpui::Context;
use sheprd_github::pull_request::{BranchChecks, Outcome};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How often a settled run is read again.
const SETTLED: Duration = Duration::from_secs(60);
/// How often a run with checks still going is read again.
const RUNNING: Duration = Duration::from_secs(15);
/// How long a failed read waits before the next.
const FAILED: Duration = Duration::from_secs(120);
/// Checkouts remembered at once; the least recently read goes first.
const LIMIT: usize = 16;

#[derive(Default)]
struct Entry {
    /// The last answer: `None` when the checkout is on another branch.
    checks: Option<BranchChecks>,
    /// When the last read finished, or `None` before the first.
    read: Option<Instant>,
    in_flight: bool,
    failed: bool,
}

impl Entry {
    fn due(&self, now: Instant) -> bool {
        if self.in_flight {
            return false;
        }
        let Some(read) = self.read else {
            return true;
        };
        let wait = if self.failed {
            FAILED
        } else if self
            .checks
            .as_ref()
            .is_some_and(|checks| checks.outcome() == Some(Outcome::Pending))
        {
            RUNNING
        } else {
            SETTLED
        };
        now.duration_since(read) >= wait
    }
}

/// What the window knows of each chat checkout's default-branch CI.
#[derive(Default)]
pub(crate) struct MainCi {
    entries: HashMap<String, Entry>,
}

impl MainCi {
    /// The default branch's checks for the checkout at `cwd`, when it has
    /// that branch out.
    pub(crate) fn get(&self, cwd: &str) -> Option<&BranchChecks> {
        self.entries.get(cwd)?.checks.as_ref()
    }

    /// Marks `cwd` as being read when it is due; whether it was.
    fn start(&mut self, cwd: &str, now: Instant) -> bool {
        if !self.entries.get(cwd).is_none_or(|entry| entry.due(now)) {
            return false;
        }
        if !self.entries.contains_key(cwd) && self.entries.len() >= LIMIT {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| !entry.in_flight)
                .min_by_key(|(_, entry)| entry.read)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    self.entries.remove(&key);
                }
                None => return false,
            }
        }
        self.entries.entry(cwd.to_owned()).or_default().in_flight = true;
        true
    }

    /// Keeps a read's answer; whether what shows changed.
    fn finish(
        &mut self,
        cwd: &str,
        result: sheprd_github::Result<Option<BranchChecks>>,
        now: Instant,
    ) -> bool {
        let entry = self.entries.entry(cwd.to_owned()).or_default();
        entry.in_flight = false;
        entry.read = Some(now);
        match result {
            Ok(checks) => {
                entry.failed = false;
                entry.checks = checks;
            }
            Err(error) => {
                // What showed stays until a read succeeds again.
                tracing::debug!(category = "main_ci", %error, "Default branch CI read failed");
                entry.failed = true;
                return false;
            }
        }
        true
    }
}

impl SheprdWindow {
    /// Reads the default branch's CI for the local chat at `pane_id` when due.
    pub(crate) fn poll_chat_main_ci(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        if !chat.target.is_local() {
            return;
        }
        let Some(cwd) = super::view::chat_cwd(chat).map(str::to_owned) else {
            return;
        };
        let Some(tokens) = self.main_tokens() else {
            return;
        };
        if !self.main_ci.start(&cwd, Instant::now()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let key = cwd.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut cooldown = None;
                    sheprd_github::pull_request::default_branch_checks(
                        &cwd,
                        &tokens,
                        || false,
                        &mut cooldown,
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.main_ci.finish(&key, result, Instant::now()) {
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
