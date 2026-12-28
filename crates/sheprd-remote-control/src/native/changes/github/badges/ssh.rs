//! The host window can keep publishing PRs while its Git probes are paused.
//! While an SSH client is reading, use the daemon's paced checkout probes
//! for its report. Keep them separate so a desktop heartbeat cannot undo one.
use super::{MAX_PULL_REQUESTS, Place, PullRequests, record_uncommitted};
use crate::{
    control::pull_requests::UnopenedBranch, hub::Layout, native::changes::local::git_unattended,
};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

/// SSH clients ask roughly once a minute.
const LOOKING: Duration = Duration::from_secs(120);
/// Allow a full pass at one checkout per tick, even on a busy host.
const FRESH: Duration = Duration::from_secs(300);

#[derive(Debug, Default)]
pub(super) struct Probes {
    asked: Option<Instant>,
    boot: String,
    known: BTreeMap<Place, (Instant, Status)>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Status {
    pub(super) dirty: Option<bool>,
    ahead: Option<u64>,
}

impl Status {
    pub(super) fn dirty_only(dirty: bool) -> Self {
        Self {
            dirty: Some(dirty),
            ahead: None,
        }
    }

    pub(super) fn read(cwd: &Path, branch: &str, compare: bool) -> Option<Self> {
        let name = git_unattended(cwd, &["symbolic-ref", "--quiet", "HEAD"]).ok()?;
        if name.trim_end().strip_prefix("refs/heads/") != Some(branch) {
            return None;
        }
        Some(Self {
            dirty: super::uncommitted(cwd),
            ahead: compare.then(|| ahead(cwd, branch)).flatten(),
        })
    }
}

/// Use the same target as the PR lookup. Only remote-tracking refs are
/// read, and a partial clone must never fetch missing objects in this probe.
fn ahead(cwd: &Path, branch: &str) -> Option<u64> {
    let base = sheprd_github::pull_request::base_repository(
        cwd.to_str()?,
        Instant::now() + Duration::from_secs(5),
        &|| false,
    )
    .ok()?;
    let prefix = format!("refs/remotes/{}/", base.remote.name());
    let head = git_unattended(cwd, &["symbolic-ref", "--quiet", &format!("{prefix}HEAD")]).ok()?;
    let default = head.trim_end().strip_prefix(&prefix)?;
    if default == branch {
        return Some(0);
    }
    let range = format!("{}..HEAD", head.trim_end());
    git_unattended(cwd, &["rev-list", "--count", "--max-count=1000", &range])
        .ok()?
        .trim()
        .parse()
        .ok()
}

pub(super) fn compare(badges: &PullRequests, (id, cwd, branch): &Place) -> bool {
    badges
        .absent
        .iter()
        .any(|entry| entry.workspace_id == *id && entry.cwd == *cwd && entry.branch == *branch)
        || badges
            .unopened
            .iter()
            .any(|entry| entry.workspace_id == *id && entry.cwd == *cwd && entry.branch == *branch)
}

impl Probes {
    pub(super) fn looking(&self, now: Instant) -> bool {
        self.asked
            .is_some_and(|at| now.saturating_duration_since(at) < LOOKING)
    }

    pub(super) fn due(&self, place: &Place, now: Instant) -> bool {
        self.known
            .get(place)
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= Duration::from_secs(30))
    }

    pub(super) fn record(
        &mut self,
        boot: &str,
        places: &[Place],
        place: Place,
        status: Status,
        now: Instant,
    ) {
        if self.boot != boot {
            self.known.clear();
            boot.clone_into(&mut self.boot);
        }
        if self.known.len() >= MAX_PULL_REQUESTS {
            self.known.retain(|known, _| places.contains(known));
        }
        self.known.insert(place, (now, status));
    }

    pub(super) fn apply(&mut self, badges: &mut PullRequests, layout: &Layout, now: Instant) {
        if !self.looking(now) || self.boot != layout.boot {
            self.known.clear();
        }
        self.asked = Some(now);
        if self.boot != layout.boot || badges.boot_id != layout.boot {
            return;
        }
        // A host without GitHub access can vouch for fresh Git marks alone.
        // Never let those marks lend freshness to a stale PR lookup.
        let mut marks = PullRequests::default();
        let current = badges.live != Some(false);
        for (place @ (id, cwd, branch), (at, status)) in &self.known {
            if now.saturating_duration_since(*at) >= FRESH
                || !layout.workspace(id).is_some_and(|workspace| {
                    workspace.cwd == *cwd && workspace.branch.as_ref() == Some(branch)
                })
            {
                continue;
            }
            if !current {
                if status.dirty == Some(true) {
                    record_uncommitted(&mut marks, place, true);
                }
                continue;
            }
            if let Some(dirty) = status.dirty {
                record_uncommitted(badges, place, dirty);
            }
            let Some(commits) = status.ahead else {
                continue;
            };
            if !compare(badges, place)
                || badges.entries.iter().any(|entry| entry.workspace_id == *id)
            {
                continue;
            }
            badges.unopened.retain(|entry| entry.workspace_id != *id);
            let mark = UnopenedBranch {
                workspace_id: id.clone(),
                cwd: cwd.clone(),
                branch: branch.clone(),
                commits,
            };
            if mark.valid() && badges.unopened.len() < MAX_PULL_REQUESTS {
                badges.unopened.push(mark);
            }
        }
        if !marks.uncommitted.is_empty() {
            marks.boot_id.clone_from(&layout.boot);
            marks.live = Some(true);
            *badges = marks;
        }
    }
}
