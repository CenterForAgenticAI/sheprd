//! The daemon's own upkeep of the workspaces' pull request badges, so they
//! stay current with no Sheprd window open on this computer.
//!
//! With `[remote] github_cli` the daemon always reads them. Without it,
//! Sheprd's published lookups come first, and the daemon reads only while
//! Sheprd is away: a report nothing keeps current is said not to be
//! ([`Upkeep::live`]), so another computer reads the pull requests itself.

mod ssh;

use super::{Failure, PACE, Reader, TTL, replaces_badge};
use crate::{
    control::pull_requests::{
        AbsentPullRequest, Details, MAX_PULL_REQUESTS, MAX_TITLE, PullRequests,
        UncommittedCheckout, WorkspacePullRequest, reported_oid,
    },
    hub::Workspace,
};
use sheprd_github::pull_request::PullRequest;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// How long Sheprd may publish nothing before it counts as away. It sends
/// its badges again every 30 seconds, changed or not.
const AWAY: Duration = Duration::from_secs(90);
/// How often a checkout is looked up again while the daemon stands in for
/// Sheprd. Several computers may spend one account's GitHub quota so.
const REFRESH: Duration = Duration::from_secs(10 * 60);
/// How soon a checkout that changed during its lookup is looked up again.
const RETRY: Duration = Duration::from_secs(5);
/// How long the daemon's last finished lookup keeps its badges live.
const LIVE: Duration = Duration::from_secs(20 * 60);

/// Who keeps the badges current, and since when.
#[derive(Debug)]
pub(super) struct Upkeep {
    started: Instant,
    ssh: Mutex<ssh::Probes>,
    /// When Sheprd last published its badges.
    published: Mutex<Option<Instant>>,
    /// When the daemon last finished a lookup of its own.
    read: Mutex<Option<Instant>>,
}

impl Default for Upkeep {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            ssh: Mutex::default(),
            published: Mutex::default(),
            read: Mutex::default(),
        }
    }
}

fn since(at: &Mutex<Option<Instant>>, now: Instant) -> Option<Duration> {
    at.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .map(|at| now.saturating_duration_since(at))
}

fn mark(at: &Mutex<Option<Instant>>, now: Instant) {
    *at.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
}

impl Upkeep {
    fn ssh(&self) -> std::sync::MutexGuard<'_, ssh::Probes> {
        self.ssh.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether Sheprd publishes no badges now. A daemon that just started
    /// gives it time to.
    fn away(&self, now: Instant) -> bool {
        since(&self.published, now).unwrap_or_else(|| now.saturating_duration_since(self.started))
            >= AWAY
    }

    fn live(&self, enabled: bool, now: Instant) -> bool {
        // An enabled daemon keeps only its own findings, never Sheprd's.
        (!enabled && since(&self.published, now).is_some_and(|age| age < AWAY))
            || since(&self.read, now).is_some_and(|age| age < LIVE)
    }
}

impl Reader {
    /// Sheprd published its badges.
    pub(crate) fn published(&self) {
        mark(&self.upkeep.published, Instant::now());
    }

    /// `badges` as told to another computer: with whether anything keeps
    /// them current.
    pub(crate) fn report(
        &self,
        badges: &PullRequests,
        layout: &crate::hub::Layout,
    ) -> PullRequests {
        let now = Instant::now();
        let mut report = badges.clone();
        report.live = Some(self.upkeep.live(self.enabled, now));
        self.upkeep.ssh().apply(&mut report, layout, now);
        report
    }

    /// Whether the daemon looks up badges itself now.
    fn leads(&self) -> bool {
        self.enabled || (self.badges && self.upkeep.away(Instant::now()))
    }
}

/// A workspace's checkout: its ID, folder, and branch.
type Place = (String, String, String);

fn place(workspace: &Workspace) -> Place {
    (
        workspace.id.clone(),
        workspace.cwd.clone(),
        workspace.branch.clone().unwrap_or_default(),
    )
}

/// The checkout to look up now: one never looked up, else the one due
/// longest by `next`.
fn due<'a>(places: &'a [Place], next: &HashMap<Place, Instant>, now: Instant) -> Option<&'a Place> {
    places
        .iter()
        .min_by_key(|place| next.get(*place))
        .filter(|place| next.get(*place).is_none_or(|due| now >= *due))
}

/// How long after `result` its checkout is looked up again; `None` when
/// pacing or a backoff held the lookup back, so it was not made.
fn wait(result: &Lookup, refresh: Duration) -> Option<Duration> {
    match result {
        Ok(Err(Failure::RateLimited | Failure::GitHubPending)) => None,
        // A commit, branch switch, or changed remote ends the old answer
        // without asking GitHub.
        Ok(Err(Failure::Gone)) => Some(RETRY),
        _ => Some(refresh),
    }
}

type Lookup = Result<Result<Option<PullRequest>, Failure>, tokio::task::JoinError>;

/// Incremental prefetch: at most one checkout per tick, shared with on-demand
/// reads. Publish only against the current boot, folder and branch identity.
pub(crate) async fn badges(state: crate::web::Shared) {
    let mut next_due: HashMap<Place, Instant> = HashMap::new();
    let mut probe = 0_usize;
    let mut tick = tokio::time::interval(PACE);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let leads = state.github.leads();
        let upkeep = &state.github.upkeep;
        let now = Instant::now();
        let looking = upkeep.ssh().looking(now);
        if !leads && !looking {
            continue;
        }
        let layout = state.hub.layout();
        let places: Vec<Place> = layout
            .workspaces
            .iter()
            .filter(|workspace| {
                !crate::hub::in_wsl(&workspace.id)
                    && workspace.checkout_folder().is_some()
                    && workspace.branch.is_some()
            })
            .take(MAX_PULL_REQUESTS)
            .map(place)
            .collect();
        if places.is_empty() {
            continue;
        }
        next_due.retain(|known, _| places.contains(known));
        let refresh = if state.github.enabled { TTL } else { REFRESH };
        let wanted = if leads {
            due(&places, &next_due, now).cloned()
        } else {
            None
        };
        // An SSH reader needs fresh Git state even with an inactive window.
        probe %= places.len();
        let candidate = &places[probe];
        let probed = (upkeep.away(now) || (looking && upkeep.ssh().due(candidate, now)))
            .then(|| candidate.clone());
        probe += 1;
        let found = async {
            let (id, cwd, branch) = wanted?;
            let worker = state.clone();
            let (folder, at) = (cwd.clone(), branch.clone());
            let result =
                tokio::task::spawn_blocking(move || worker.github.pull_request(&folder, &at)).await;
            Some(((id, cwd, branch), result))
        };
        let dirty = async {
            let place = probed?;
            let compare = looking && ssh::compare(&state.pull_requests.borrow(), &place);
            tokio::task::spawn_blocking(move || {
                let cwd = Path::new(&place.1);
                let status = if looking {
                    ssh::Status::read(cwd, &place.2, compare)?
                } else {
                    ssh::Status::dirty_only(uncommitted(cwd)?)
                };
                Some((place, status))
            })
            .await
            .ok()?
        };
        let (found, dirty) = tokio::join!(found, dirty);
        if let Some((place, result)) = &found {
            if let Some(wait) = wait(result, refresh) {
                next_due.insert(place.clone(), Instant::now() + wait);
            }
            if matches!(result, Ok(Ok(_))) {
                mark(&state.github.upkeep.read, Instant::now());
            }
        }
        let current = state.hub.layout();
        if current.boot != layout.boot {
            continue;
        }
        let listed = |id: &str, cwd: &str, branch: &str| {
            current
                .workspace(id)
                .is_some_and(|now| now.cwd == cwd && now.branch.as_deref() == Some(branch))
        };
        if looking
            && let Some((place, status)) = &dirty
            && listed(&place.0, &place.1, &place.2)
        {
            upkeep.ssh().record(
                &layout.boot,
                &places,
                place.clone(),
                *status,
                Instant::now(),
            );
        }
        if !leads {
            continue;
        }
        state.pull_requests.send_if_modified(|shown| {
            // Sheprd may have published again while this worker read: its
            // badges stand.
            if !state.github.leads() {
                return false;
            }
            let mut next = if shown.boot_id == current.boot {
                shown.as_ref().clone()
            } else {
                PullRequests {
                    boot_id: current.boot.clone(),
                    ..PullRequests::default()
                }
            };
            next.entries
                .retain(|entry| listed(&entry.workspace_id, &entry.cwd, &entry.branch));
            next.absent
                .retain(|entry| listed(&entry.workspace_id, &entry.cwd, &entry.branch));
            next.unopened
                .retain(|entry| listed(&entry.workspace_id, &entry.cwd, &entry.branch));
            next.uncommitted
                .retain(|entry| listed(&entry.workspace_id, &entry.cwd, &entry.branch));
            if let Some((place, result)) = &found
                && listed(&place.0, &place.1, &place.2)
            {
                record(&mut next, place, result);
            }
            if let Some((place, status)) = &dirty
                && let Some(dirty) = status.dirty
                && state.github.upkeep.away(Instant::now())
                && listed(&place.0, &place.1, &place.2)
            {
                record_uncommitted(&mut next, place, dirty);
            }
            if !next.valid() || shown.as_ref() == &next {
                return false;
            }
            *shown = Arc::new(next);
            true
        });
    }
}

/// Whether the checkout at `cwd` has uncommitted changes, untracked files
/// included; `None` when Git cannot say. A checkout whose own config names
/// filter commands is never read, as nobody asked for this, and counts as
/// clean so that a mark Sheprd left does not outlive the changes.
fn uncommitted(cwd: &Path) -> Option<bool> {
    if own_filters(cwd)? {
        return Some(false);
    }
    // Not into submodules, whose own config this did not check.
    let status = [
        "status",
        "--porcelain",
        "--untracked-files=normal",
        "--ignore-submodules=dirty",
    ];
    super::super::local::git_unattended(cwd, &status)
        .ok()
        .map(|status| !status.is_empty())
}

/// Whether the checkout's own config, not the user's, defines content
/// filters, which `git status` runs on changed files.
fn own_filters(cwd: &Path) -> Option<bool> {
    let config =
        super::super::local::git(cwd, &["config", "--null", "--show-scope", "--list"]).ok()?;
    // Each setting is its scope, then its key and value.
    let mut fields = config.split('\0');
    while let (Some(scope), Some(setting)) = (fields.next(), fields.next()) {
        if matches!(scope, "local" | "worktree") && setting.starts_with("filter.") {
            return Some(true);
        }
    }
    Some(false)
}

fn record_uncommitted(badges: &mut PullRequests, (id, cwd, branch): &Place, dirty: bool) {
    let known = badges
        .uncommitted
        .iter()
        .position(|mark| mark.workspace_id == *id);
    let mark = UncommittedCheckout {
        workspace_id: id.clone(),
        cwd: cwd.clone(),
        branch: branch.clone(),
    };
    match known {
        Some(index) if dirty => badges.uncommitted[index] = mark,
        Some(index) => {
            badges.uncommitted.remove(index);
        }
        None if dirty && mark.valid() && badges.uncommitted.len() < MAX_PULL_REQUESTS => {
            badges.uncommitted.push(mark);
        }
        None => {}
    }
}

fn record(badges: &mut PullRequests, (id, cwd, branch): &Place, result: &Lookup) {
    if !replaces_badge(result) {
        return;
    }
    badges.entries.retain(|entry| entry.workspace_id != *id);
    badges.absent.retain(|entry| entry.workspace_id != *id);
    // Sheprd's note that no pull request carries the commits yet stands only
    // while a lookup still finds none.
    if !matches!(result, Ok(Ok(None))) {
        badges.unopened.retain(|entry| entry.workspace_id != *id);
    }
    match result {
        // Looked up and found none, unlike a workspace not reached yet.
        Ok(Ok(None)) => {
            let entry = AbsentPullRequest {
                workspace_id: id.clone(),
                cwd: cwd.clone(),
                branch: branch.clone(),
            };
            if entry.valid() && badges.absent.len() < MAX_PULL_REQUESTS {
                badges.absent.push(entry);
            }
        }
        Ok(Ok(Some(pr))) => {
            let entry = WorkspacePullRequest {
                workspace_id: id.clone(),
                cwd: cwd.clone(),
                branch: branch.clone(),
                number: pr.number,
                tone: pr.tone(),
                title: pr
                    .title
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(MAX_TITLE)
                    .collect(),
                state: pr.state,
                details: Details::of(pr),
                facts: crate::control::recommendations::PrFacts::of(pr),
                head_oid: reported_oid(&pr.head_ref_oid),
                url: pr.url.clone(),
            };
            if entry.valid() && badges.entries.len() < MAX_PULL_REQUESTS {
                badges.entries.push(entry);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
