//! Background automatic Git pull for local repositories.
//!
//! One dedicated worker thread owns every `git fetch` and fast-forward child
//! process, separate from [`super::Git`]'s fast working-tree status worker so
//! network fetches never stall status counts, commits, or pushes.
//!
//! For each tracked local repository, a pass fetches every remote referenced by
//! its local branches' configured upstreams and fast-forwards every behind local
//! branch — the main/default branch and all other branches alike:
//! - Checked-out branches (in the main checkout or any linked worktree) are
//!   fast-forwarded in place with `git merge --ff-only --no-overwrite-ignore`
//!   only when the worktree is idle (checked against live busy state right
//!   before writing), has no tracked uncommitted/staged/submodule changes, has
//!   no merge/rebase/cherry-pick/revert/bisect in progress, and still sits on
//!   the expected branch and commit.
//! - Non-checked-out local branches are fast-forwarded atomically with
//!   `git update-ref` compare-and-swap against their previous OID, excluding
//!   any branch owned by a paused detached-HEAD rebase or bisect.
//!
//! Diverged branches, branches with local unpushed commits, dirty worktrees,
//! and worktrees with a working or blocked agent are left untouched.

mod ops;

use super::restack::commit_id;
use ops::{
    LocalBranch, cancelled_error, fast_forward_ref, fast_forward_worktree, fetch_remote,
    is_ancestor, list_local_branches, list_worktrees, resolve_common_dir, resolve_remote_refs,
    valid_remote_name,
};
use sheprd_github::pull_request::Input;
use std::{
    collections::{HashSet, VecDeque},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// How often each repository is checked for remote changes after a clean pass.
const REFRESH: Duration = Duration::from_secs(60);
/// Backoff after a fetch or repository error (offline, auth failure, etc.).
const ERROR_BACKOFF: Duration = Duration::from_secs(300);
/// Minimum interval between scheduling scans on the UI tick.
const SCAN_INTERVAL: Duration = Duration::from_secs(1);
/// Maximum number of local repositories tracked at once.
const REPO_LIMIT: usize = 32;
/// Maximum number of distinct remotes fetched in one repository pass.
const REMOTE_LIMIT: usize = 8;
/// Maximum number of busy checkout hints forwarded to the worker.
const BUSY_LIMIT: usize = 128;
/// Network deadline for fetching one remote.
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);
/// Local read-only Git command deadline.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(15);
/// Wall-clock limit before a stalled pass (such as a hung LFS smudge during a
/// merge) detaches its worker thread without killing Git mid-write, so other
/// repositories continue to be served.
const WORKER_STALL_TIMEOUT: Duration = Duration::from_secs(600);

/// One local checkout observed by the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    pub input: Input,
    /// True while an agent is working/blocked or a manual Git action runs here.
    pub busy: bool,
}

/// Branches that were fast-forwarded in one repository pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pulled {
    pub repo_key: String,
    pub branches: Vec<String>,
}

/// Summary of a single repository auto-pull pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub repo_key: String,
    pub pulled: Vec<String>,
    pub skipped: usize,
    pub fetch_failed: bool,
}

/// Live busy state shared between the UI thread and the worker thread so an
/// agent or manual Git action that starts during a fetch is observed before any
/// working tree is written.
#[derive(Clone, Debug, Default)]
struct LiveBusy {
    /// Raw checkout paths currently busy in any window.
    checkouts: Vec<String>,
    /// `(repo_group_key, branch)` pairs currently busy in any window.
    branches: Vec<(String, String)>,
}

impl LiveBusy {
    fn is_busy(&self, job_key: &str, common_dir: &str, worktree: &str, branch: &str) -> bool {
        let canonical_common = std::fs::canonicalize(common_dir).ok();
        let branch_busy = self.branches.iter().any(|(repo_key, busy_branch)| {
            busy_branch == branch
                && (repo_key == job_key
                    || repo_key == common_dir
                    || canonical_common.as_ref().is_some_and(|expected| {
                        std::fs::canonicalize(repo_key)
                            .ok()
                            .is_some_and(|actual| actual == *expected)
                    }))
        });
        if branch_busy {
            return true;
        }
        let canonical_wt = std::fs::canonicalize(worktree).ok();
        self.checkouts.iter().any(|busy_path| {
            busy_path == worktree
                || canonical_wt.as_ref().is_some_and(|expected| {
                    std::fs::canonicalize(busy_path)
                        .ok()
                        .is_some_and(|actual| actual == *expected)
                })
        })
    }
}

#[derive(Clone, Debug)]
struct Job {
    key: String,
    seed: Input,
}

struct Entry {
    key: String,
    seed: Input,
    due: Instant,
}

struct Worker {
    cancel: Arc<AtomicBool>,
    requests: mpsc::SyncSender<Job>,
    results: mpsc::Receiver<(String, crate::Result<Outcome>)>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Scheduler and dedicated background worker for automatic Git pulling.
/// Dropping it cancels any in-flight read/fetch work; writes are never killed
/// mid-flight.
#[derive(Default)]
pub struct AutoPull {
    worker: Option<Worker>,
    live_busy: Arc<Mutex<LiveBusy>>,
    in_flight: Option<(String, Instant)>,
    entries: Vec<Entry>,
    queue: VecDeque<String>,
    next_scan: Option<Instant>,
}

impl AutoPull {
    /// Update the tracked local checkouts without performing disk or Git I/O on
    /// the caller's thread. Deduplicates repositories by key, publishes fresh
    /// live busy state to the worker, and schedules due passes on [`SCAN_INTERVAL`].
    pub fn sync(&mut self, checkouts: impl IntoIterator<Item = Checkout>, now: Instant) {
        let mut grouped: Vec<(String, Input)> = Vec::new();
        let mut busy_checkouts: Vec<String> = Vec::new();
        let mut busy_branches: Vec<(String, String)> = Vec::new();

        for checkout in checkouts {
            if checkout.busy
                && let Some(path) = checkout.input.checkout.as_deref()
                && !path.is_empty()
                && busy_checkouts.len() < BUSY_LIMIT
                && !busy_checkouts.iter().any(|existing| existing == path)
            {
                busy_checkouts.push(path.to_owned());
            }
            let Some(key) = repo_group_key(&checkout.input) else {
                continue;
            };
            if checkout.busy
                && !checkout.input.branch.is_empty()
                && busy_branches.len() < BUSY_LIMIT
                && !busy_branches
                    .iter()
                    .any(|(k, b)| k == key && b == &checkout.input.branch)
            {
                busy_branches.push((key.to_owned(), checkout.input.branch.clone()));
            }
            if let Some((_, seed)) = grouped.iter_mut().find(|(k, _)| k == key) {
                if seed.repo_key.is_none() && checkout.input.repo_key.is_some() {
                    *seed = checkout.input;
                }
            } else if grouped.len() < REPO_LIMIT {
                grouped.push((key.to_owned(), checkout.input));
            }
        }

        if let Ok(mut live) = self.live_busy.lock() {
            live.checkouts = busy_checkouts;
            live.branches = busy_branches;
        }

        self.entries
            .retain(|entry| grouped.iter().any(|(key, _)| key == &entry.key));
        self.queue
            .retain(|key| grouped.iter().any(|(k, _)| k == key));
        for (key, seed) in grouped {
            if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
                entry.seed = seed;
            } else {
                self.entries.push(Entry {
                    key,
                    seed,
                    due: now,
                });
            }
        }
        if self.next_scan.is_some_and(|next| now < next) {
            return;
        }
        self.next_scan = Some(now + SCAN_INTERVAL);
        for entry in &self.entries {
            if now >= entry.due
                && self
                    .in_flight
                    .as_ref()
                    .is_none_or(|(key, _)| key != &entry.key)
                && !self.queue.contains(&entry.key)
            {
                self.queue.push_back(entry.key.clone());
            }
        }
    }

    /// Drain any completed repository pass and dispatch the next queued one.
    /// Returns any repositories in which one or more branches were pulled.
    pub fn poll(&mut self, now: Instant) -> Vec<Pulled> {
        let mut pulled = Vec::new();
        if let Some(worker) = &self.worker {
            match worker.results.try_recv() {
                Ok((key, result)) => {
                    self.in_flight = None;
                    let wait = match result {
                        Ok(outcome) => {
                            if !outcome.pulled.is_empty() {
                                pulled.push(Pulled {
                                    repo_key: outcome.repo_key,
                                    branches: outcome.pulled,
                                });
                            }
                            if outcome.fetch_failed {
                                ERROR_BACKOFF
                            } else {
                                REFRESH
                            }
                        }
                        Err(_) => ERROR_BACKOFF,
                    };
                    if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
                        entry.due = now + wait;
                    }
                    self.queue.retain(|queued| queued != &key);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.in_flight = None;
                    self.worker = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if let Some((key, started)) = &self.in_flight
                        && now.saturating_duration_since(*started) >= WORKER_STALL_TIMEOUT
                    {
                        let stalled = key.clone();
                        if let Some(entry) =
                            self.entries.iter_mut().find(|entry| entry.key == stalled)
                        {
                            entry.due = now + ERROR_BACKOFF;
                        }
                        self.queue.retain(|queued| queued != &stalled);
                        self.in_flight = None;
                        // Detach the wedged worker without killing an in-progress Git write;
                        // a fresh worker serves other repositories immediately.
                        self.worker = None;
                    }
                }
            }
        }
        if self.in_flight.is_some() {
            return pulled;
        }
        let job = loop {
            let Some(key) = self.queue.pop_front() else {
                return pulled;
            };
            let Some(entry) = self.entries.iter().find(|entry| entry.key == key) else {
                continue;
            };
            if now < entry.due {
                continue;
            }
            break Job {
                key: entry.key.clone(),
                seed: entry.seed.clone(),
            };
        };
        if self.worker.is_none() {
            let (requests, incoming) = mpsc::sync_channel::<Job>(1);
            let (outgoing, results) = mpsc::sync_channel(1);
            let cancel = Arc::new(AtomicBool::new(false));
            let worker_cancel = cancel.clone();
            let live_busy = self.live_busy.clone();
            match thread::Builder::new()
                .name("herdr-auto-pull".into())
                .spawn(move || {
                    for job in incoming {
                        let cancelled = || worker_cancel.load(Ordering::Relaxed);
                        let key = job.key.clone();
                        let busy_ref = &live_busy;
                        let result = sync_repository_with(
                            &job.seed,
                            &cancelled,
                            &|common_dir, worktree, branch| {
                                let snapshot = busy_ref.lock().ok().map(|live| live.clone());
                                snapshot.is_some_and(|live| {
                                    live.is_busy(&key, common_dir, worktree, branch)
                                })
                            },
                        );
                        if outgoing.send((job.key, result)).is_err() {
                            break;
                        }
                    }
                }) {
                Ok(_) => {
                    self.worker = Some(Worker {
                        cancel,
                        requests,
                        results,
                    })
                }
                Err(_) => {
                    if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == job.key)
                    {
                        entry.due = now + ERROR_BACKOFF;
                    }
                    return pulled;
                }
            }
        }
        if let Some(worker) = &self.worker {
            let key = job.key.clone();
            match worker.requests.try_send(job) {
                Ok(()) => self.in_flight = Some((key, now)),
                Err(mpsc::TrySendError::Full(job)) => {
                    self.queue.push_front(job.key);
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    self.worker = None;
                }
            }
        }
        pulled
    }

    /// Stop the worker, cancel any in-flight fetch, and forget scheduled state.
    pub fn reset(&mut self) {
        self.worker = None;
        self.in_flight = None;
        self.entries.clear();
        self.queue.clear();
        self.next_scan = None;
        if let Ok(mut live) = self.live_busy.lock() {
            live.checkouts.clear();
            live.branches.clear();
        }
    }
}

fn repo_group_key(input: &Input) -> Option<&str> {
    input
        .repo_key
        .as_deref()
        .filter(|key| !key.is_empty())
        .or_else(|| input.checkout.as_deref().filter(|path| !path.is_empty()))
}

/// Fetch all remotes referenced by local branches in `seed`'s repository, then
/// fast-forward every behind local branch (main/default and all other branches).
pub fn sync_repository(
    seed: &Input,
    busy_checkouts: &[String],
    busy_branches: &[String],
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Outcome> {
    let busy_paths: HashSet<_> = busy_checkouts
        .iter()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect();
    sync_repository_with(seed, cancelled, &|_common_dir, worktree, branch| {
        busy_branches.iter().any(|b| b == branch)
            || busy_checkouts.iter().any(|p| p == worktree)
            || std::fs::canonicalize(worktree)
                .ok()
                .is_some_and(|canonical| busy_paths.contains(&canonical))
    })
}

/// [`sync_repository`] with a live `is_busy(common_dir, worktree, branch)`
/// predicate checked after fetching and immediately before writing.
pub fn sync_repository_with(
    seed: &Input,
    cancelled: &impl Fn() -> bool,
    is_busy: &impl Fn(&str, &str, &str) -> bool,
) -> crate::Result<Outcome> {
    let common_dir = resolve_common_dir(seed, Instant::now() + LOCAL_TIMEOUT, cancelled)?;
    let mut outcome = Outcome {
        repo_key: common_dir.clone(),
        ..Outcome::default()
    };

    let initial_branches =
        list_local_branches(&common_dir, Instant::now() + LOCAL_TIMEOUT, cancelled)?;
    let mut remotes: Vec<String> = Vec::new();
    for branch in &initial_branches {
        if valid_remote_name(&branch.remote)
            && !remotes.contains(&branch.remote)
            && remotes.len() < REMOTE_LIMIT
        {
            remotes.push(branch.remote.clone());
        }
    }
    if remotes.is_empty() {
        return Ok(outcome);
    }

    let mut fetched: HashSet<String> = HashSet::new();
    for remote in &remotes {
        if cancelled() {
            return Err(cancelled_error());
        }
        match fetch_remote(
            &common_dir,
            remote,
            Instant::now() + FETCH_TIMEOUT,
            cancelled,
        ) {
            Ok(true) => {
                fetched.insert(remote.clone());
            }
            Ok(false) => {
                outcome.fetch_failed = true;
            }
            Err(error) => return Err(error),
        }
    }
    if fetched.is_empty() {
        return Ok(outcome);
    }

    // Re-read local branches and their remote-tracking refs after fetch so OIDs
    // reflect what just arrived and any concurrent local commits.
    let branches = list_local_branches(&common_dir, Instant::now() + LOCAL_TIMEOUT, cancelled)?;
    let tracked: Vec<LocalBranch> = branches
        .into_iter()
        .filter(|branch| {
            fetched.contains(&branch.remote)
                && branch.upstream_ref.starts_with("refs/remotes/")
                && commit_id(&branch.local_oid)
        })
        .collect();
    if tracked.is_empty() {
        return Ok(outcome);
    }

    let mut upstream_refs: Vec<&str> = Vec::new();
    for branch in &tracked {
        if !upstream_refs.contains(&branch.upstream_ref.as_str()) {
            upstream_refs.push(branch.upstream_ref.as_str());
        }
    }
    let remote_oids = resolve_remote_refs(
        &common_dir,
        &upstream_refs,
        Instant::now() + LOCAL_TIMEOUT,
        cancelled,
    )?;

    let behind_candidates: Vec<(LocalBranch, String)> = tracked
        .into_iter()
        .filter_map(|branch| {
            let upstream_oid = remote_oids.get(&branch.upstream_ref)?.clone();
            if upstream_oid == branch.local_oid || !commit_id(&upstream_oid) {
                return None;
            }
            Some((branch, upstream_oid))
        })
        .collect();
    if behind_candidates.is_empty() {
        return Ok(outcome);
    }

    let worktrees = list_worktrees(&common_dir, Instant::now() + LOCAL_TIMEOUT, cancelled)?;

    for (branch, upstream_oid) in behind_candidates {
        if cancelled() {
            return Err(cancelled_error());
        }
        if worktrees.in_progress_branches.contains(&branch.name) {
            outcome.skipped += 1;
            continue;
        }
        let fast_forwardable = is_ancestor(
            &common_dir,
            &branch.local_oid,
            &upstream_oid,
            Instant::now() + LOCAL_TIMEOUT,
            cancelled,
        )?;
        if !fast_forwardable {
            outcome.skipped += 1;
            continue;
        }
        let pulled = match worktrees.by_branch.get(&branch.name) {
            Some(trees) => {
                if trees.len() != 1 {
                    false
                } else {
                    let tree = &trees[0];
                    if tree.bare
                        || tree.prunable
                        || !Path::new(&tree.path).is_dir()
                        || is_busy(&common_dir, &tree.path, &branch.name)
                    {
                        false
                    } else {
                        let check_busy = |wt: &str, b: &str| is_busy(&common_dir, wt, b);
                        fast_forward_worktree(
                            &tree.path,
                            &branch.name,
                            &branch.local_oid,
                            &upstream_oid,
                            Instant::now() + LOCAL_TIMEOUT,
                            cancelled,
                            &check_busy,
                        )?
                    }
                }
            }
            None => fast_forward_ref(&common_dir, &branch.name, &branch.local_oid, &upstream_oid)?,
        };
        if pulled {
            outcome.pulled.push(branch.name);
        } else {
            outcome.skipped += 1;
        }
    }

    Ok(outcome)
}

#[cfg(test)]
mod tests;
