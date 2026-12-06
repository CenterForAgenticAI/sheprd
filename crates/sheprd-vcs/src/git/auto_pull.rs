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
//!   fast-forwarded in place with `git merge --ff-only` only when the worktree
//!   is idle, has no tracked uncommitted/staged/submodule changes, has no
//!   merge/rebase/cherry-pick/revert/bisect in progress, and still sits on the
//!   expected branch and commit.
//! - Non-checked-out local branches are fast-forwarded atomically with
//!   `git update-ref` compare-and-swap against their previous OID.
//!
//! Diverged branches, branches with local unpushed commits, dirty worktrees,
//! and worktrees with a working or blocked agent are left untouched.

use super::{Error, restack::commit_id};
use sheprd_github::pull_request::{Input, clean, run, run_bytes};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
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
/// Maximum number of local branches inspected in one repository pass.
const BRANCH_LIMIT: usize = 256;
/// Maximum number of busy checkout hints forwarded to the worker.
const BUSY_LIMIT: usize = 128;
/// Network deadline for fetching one remote.
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);
/// Local Git command deadline.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Files or directories inside a worktree's own `git-dir` that indicate an
/// in-progress Git state machine (merge, rebase, cherry-pick, revert, bisect).
const IN_PROGRESS_MARKERS: &[&str] = &[
    "MERGE_HEAD",
    "REBASE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "rebase-merge",
    "rebase-apply",
];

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

#[derive(Clone, Debug)]
struct Job {
    key: String,
    seed: Input,
    busy_checkouts: Vec<String>,
    busy_branches: Vec<String>,
}

struct Entry {
    key: String,
    seed: Input,
    busy_branches: Vec<String>,
    due: Instant,
}

struct Worker {
    requests: mpsc::SyncSender<(u64, Job)>,
    results: mpsc::Receiver<(String, crate::Result<Outcome>)>,
}

/// Scheduler and dedicated background worker for automatic Git pulling.
/// Dropping it cancels any in-flight read/fetch work; writes are never killed
/// mid-flight.
#[derive(Default)]
pub struct AutoPull {
    worker: Option<Worker>,
    generation: Arc<AtomicU64>,
    busy: bool,
    entries: Vec<Entry>,
    busy_checkouts: Vec<String>,
    queue: VecDeque<String>,
    next_scan: Option<Instant>,
}

impl Drop for AutoPull {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

impl AutoPull {
    /// Update the tracked local checkouts without performing disk or Git I/O on
    /// the caller's thread. Deduplicates repositories by key and schedules due
    /// passes on [`SCAN_INTERVAL`].
    pub fn sync(&mut self, checkouts: impl IntoIterator<Item = Checkout>, now: Instant) {
        let mut grouped: Vec<(String, Input, Vec<String>)> = Vec::new();
        let mut busy_checkouts: Vec<String> = Vec::new();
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
            if let Some((_, seed, branches)) = grouped.iter_mut().find(|(k, _, _)| k == key) {
                if seed.repo_key.is_none() && checkout.input.repo_key.is_some() {
                    *seed = checkout.input.clone();
                }
                if checkout.busy
                    && !checkout.input.branch.is_empty()
                    && branches.len() < BUSY_LIMIT
                    && !branches.iter().any(|b| b == &checkout.input.branch)
                {
                    branches.push(checkout.input.branch);
                }
            } else if grouped.len() < REPO_LIMIT {
                let mut branches = Vec::new();
                if checkout.busy && !checkout.input.branch.is_empty() {
                    branches.push(checkout.input.branch.clone());
                }
                grouped.push((key.to_owned(), checkout.input, branches));
            }
        }
        self.busy_checkouts = busy_checkouts;
        self.entries
            .retain(|entry| grouped.iter().any(|(key, _, _)| key == &entry.key));
        self.queue
            .retain(|key| grouped.iter().any(|(k, _, _)| k == key));
        for (key, seed, busy_branches) in grouped {
            if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
                entry.seed = seed;
                entry.busy_branches = busy_branches;
            } else {
                self.entries.push(Entry {
                    key,
                    seed,
                    busy_branches,
                    due: now,
                });
            }
        }
        if self.next_scan.is_some_and(|next| now < next) {
            return;
        }
        self.next_scan = Some(now + SCAN_INTERVAL);
        for entry in &self.entries {
            if now >= entry.due && !self.queue.contains(&entry.key) {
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
                    self.busy = false;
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
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.busy = false;
                    self.worker = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.busy {
            return pulled;
        }
        let Some(key) = self.queue.pop_front() else {
            return pulled;
        };
        let Some(entry) = self.entries.iter().find(|entry| entry.key == key) else {
            return pulled;
        };
        let job = Job {
            key: entry.key.clone(),
            seed: entry.seed.clone(),
            busy_checkouts: self.busy_checkouts.clone(),
            busy_branches: entry.busy_branches.clone(),
        };
        if self.worker.is_none() {
            let (requests, incoming) = mpsc::sync_channel::<(u64, Job)>(1);
            let (outgoing, results) = mpsc::sync_channel(1);
            let current = self.generation.clone();
            match thread::Builder::new()
                .name("herdr-auto-pull".into())
                .spawn(move || {
                    for (generation, job) in incoming {
                        let cancelled = || current.load(Ordering::Relaxed) != generation;
                        let result = sync_repository(
                            &job.seed,
                            &job.busy_checkouts,
                            &job.busy_branches,
                            &cancelled,
                        );
                        if outgoing.send((job.key, result)).is_err() {
                            break;
                        }
                    }
                }) {
                Ok(_) => self.worker = Some(Worker { requests, results }),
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
            let generation = self.generation.load(Ordering::Relaxed);
            match worker.requests.try_send((generation, job)) {
                Ok(()) => self.busy = true,
                Err(mpsc::TrySendError::Full((_, job))) => {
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
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.worker = None;
        self.busy = false;
        self.entries.clear();
        self.busy_checkouts.clear();
        self.queue.clear();
        self.next_scan = None;
    }
}

fn repo_group_key(input: &Input) -> Option<&str> {
    input
        .repo_key
        .as_deref()
        .filter(|key| !key.is_empty())
        .or_else(|| input.checkout.as_deref().filter(|path| !path.is_empty()))
}

#[derive(Clone, Debug)]
struct LocalBranch {
    name: String,
    local_oid: String,
    upstream_ref: String,
    remote: String,
}

#[derive(Clone, Debug)]
struct Worktree {
    path: String,
    bare: bool,
    prunable: bool,
}

/// Fetch all remotes referenced by local branches in `seed`'s repository, then
/// fast-forward every behind local branch (main/default and all other branches).
pub fn sync_repository(
    seed: &Input,
    busy_checkouts: &[String],
    busy_branches: &[String],
    cancelled: &impl Fn() -> bool,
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
    let busy_paths: HashSet<PathBuf> = busy_checkouts
        .iter()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect();

    for (branch, upstream_oid) in behind_candidates {
        if cancelled() {
            return Err(cancelled_error());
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
        let pulled = match worktrees.get(&branch.name) {
            Some(trees) => {
                if trees.len() != 1 {
                    false
                } else {
                    let tree = &trees[0];
                    let path_busy = std::fs::canonicalize(&tree.path)
                        .ok()
                        .is_some_and(|canonical| busy_paths.contains(&canonical));
                    let branch_busy = busy_branches.iter().any(|b| b == &branch.name);
                    if tree.bare
                        || tree.prunable
                        || path_busy
                        || branch_busy
                        || !Path::new(&tree.path).is_dir()
                    {
                        false
                    } else {
                        fast_forward_worktree(
                            &tree.path,
                            &branch.name,
                            &branch.local_oid,
                            &upstream_oid,
                            Instant::now() + LOCAL_TIMEOUT,
                            cancelled,
                        )?
                    }
                }
            }
            None => fast_forward_ref(
                &common_dir,
                &branch.name,
                &branch.local_oid,
                &upstream_oid,
                Instant::now() + LOCAL_TIMEOUT,
            )?,
        };
        if pulled {
            outcome.pulled.push(branch.name);
        } else {
            outcome.skipped += 1;
        }
    }

    Ok(outcome)
}

fn resolve_common_dir(
    seed: &Input,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<String> {
    let mut command = sheprd_client::new_command("git");
    command.args(["-c", "core.fsmonitor=false", "--no-optional-locks"]);
    if let Some(checkout) = seed.checkout.as_deref().filter(|path| !path.is_empty()) {
        if !Path::new(checkout).is_absolute() {
            return Err(sheprd_github::Error::from(
                sheprd_github::pull_request::Error::AbsolutePath,
            )
            .into());
        }
        command.args(["-C", checkout]);
    } else if let Some(key) = seed.repo_key.as_deref().filter(|key| !key.is_empty()) {
        if !Path::new(key).is_absolute() {
            return Err(sheprd_github::Error::from(
                sheprd_github::pull_request::Error::AbsolutePath,
            )
            .into());
        }
        command.args(["--git-dir", key]);
    } else {
        return Err(Error::NoCheckout.into());
    }
    command.args(["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let (ok, output) = run(&mut command, deadline, cancelled)?;
    if !ok {
        return Err(Error::Failed {
            operation: "resolve repository",
            details: clean(output.trim()),
        }
        .into());
    }
    let raw = output.trim_end_matches(['\r', '\n']);
    let canonical = std::fs::canonicalize(raw)
        .ok()
        .and_then(|path| path.to_str().map(str::to_owned))
        .unwrap_or_else(|| raw.to_owned());
    Ok(canonical)
}

fn read_git_dir_cmd(common_dir: &str, args: &[&str]) -> Command {
    let mut command = sheprd_client::new_command("git");
    command
        .args([
            "-c",
            "core.fsmonitor=false",
            "--no-optional-locks",
            "--git-dir",
            common_dir,
        ])
        .args(args);
    command
}

fn list_local_branches(
    common_dir: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Vec<LocalBranch>> {
    let count = format!("--count={BRANCH_LIMIT}");
    let mut command = read_git_dir_cmd(
        common_dir,
        &[
            "for-each-ref",
            &count,
            "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:remotename)",
            "--",
            "refs/heads",
        ],
    );
    let (ok, output) = run(&mut command, deadline, cancelled)?;
    if !ok {
        return Err(Error::Failed {
            operation: "list local branches",
            details: clean(output.trim()),
        }
        .into());
    }
    let mut branches = Vec::new();
    for line in output.lines() {
        let mut fields = line.split('\0');
        let (Some(full_ref), Some(local_oid), Some(upstream_ref), Some(remote)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(name) = full_ref.strip_prefix("refs/heads/") else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        branches.push(LocalBranch {
            name: name.to_owned(),
            local_oid: local_oid.to_owned(),
            upstream_ref: upstream_ref.to_owned(),
            remote: remote.to_owned(),
        });
    }
    Ok(branches)
}

fn resolve_remote_refs(
    common_dir: &str,
    refs: &[&str],
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<HashMap<String, String>> {
    let mut args = vec!["for-each-ref", "--format=%(refname)%00%(objectname)", "--"];
    args.extend_from_slice(refs);
    let mut command = read_git_dir_cmd(common_dir, &args);
    let (ok, output) = run(&mut command, deadline, cancelled)?;
    if !ok {
        return Err(Error::Failed {
            operation: "read remote-tracking refs",
            details: clean(output.trim()),
        }
        .into());
    }
    let mut map = HashMap::new();
    for line in output.lines() {
        let Some((name, oid)) = line.split_once('\0') else {
            continue;
        };
        if !name.is_empty() && !oid.is_empty() {
            map.insert(name.to_owned(), oid.to_owned());
        }
    }
    Ok(map)
}

fn fetch_remote(
    common_dir: &str,
    remote: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    let mut command = sheprd_client::new_command("git");
    command
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "credential.interactive=never",
            "--git-dir",
            common_dir,
            "fetch",
            "--no-tags",
            "--quiet",
            remote,
        ])
        .env("GCM_INTERACTIVE", "never")
        .env("SSH_ASKPASS_REQUIRE", "never");
    let (ok, _) = run(&mut command, deadline, cancelled)?;
    Ok(ok)
}

fn list_worktrees(
    common_dir: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<HashMap<String, Vec<Worktree>>> {
    let mut command = read_git_dir_cmd(common_dir, &["worktree", "list", "--porcelain", "-z"]);
    let (ok, output) = run(&mut command, deadline, cancelled)?;
    if !ok {
        return Err(Error::Failed {
            operation: "list worktrees",
            details: clean(output.trim()),
        }
        .into());
    }
    let mut by_branch: HashMap<String, Vec<Worktree>> = HashMap::new();
    for record in output.split("\0\0") {
        let mut fields = record.split('\0');
        let Some(path) = fields
            .next()
            .and_then(|line| line.strip_prefix("worktree "))
        else {
            continue;
        };
        let mut branch: Option<String> = None;
        let mut bare = false;
        let mut prunable = false;
        for field in fields {
            if let Some(name) = field.strip_prefix("branch refs/heads/") {
                branch = Some(name.to_owned());
            } else if field == "bare" {
                bare = true;
            } else if field == "prunable" || field.starts_with("prunable ") {
                prunable = true;
            }
        }
        if let Some(branch) = branch {
            by_branch.entry(branch).or_default().push(Worktree {
                path: path.to_owned(),
                bare,
                prunable,
            });
        }
    }
    Ok(by_branch)
}

fn is_ancestor(
    common_dir: &str,
    older: &str,
    newer: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    let mut command = read_git_dir_cmd(common_dir, &["merge-base", "--is-ancestor", older, newer]);
    let (ok, _) = run(&mut command, deadline, cancelled)?;
    Ok(ok)
}

fn in_progress_operation(
    worktree: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    let mut command = super::command(
        worktree,
        &["rev-parse", "--path-format=absolute", "--git-dir"],
    );
    let (ok, output) = run(&mut command, deadline, cancelled)?;
    if !ok {
        return Ok(true);
    }
    let git_dir = Path::new(output.trim_end_matches(['\r', '\n']));
    Ok(IN_PROGRESS_MARKERS
        .iter()
        .any(|marker| git_dir.join(marker).exists()))
}

fn fast_forward_worktree(
    worktree: &str,
    branch: &str,
    local_oid: &str,
    upstream_oid: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    if in_progress_operation(worktree, deadline, cancelled)? {
        return Ok(false);
    }
    let (on_branch, current_ref) = run(
        &mut super::command(worktree, &["symbolic-ref", "--quiet", "HEAD"]),
        deadline,
        cancelled,
    )?;
    if !on_branch || current_ref.trim_end_matches(['\r', '\n']) != format!("refs/heads/{branch}") {
        return Ok(false);
    }
    let (has_head, head_oid) = run(
        &mut super::command(worktree, &["rev-parse", "--verify", "HEAD"]),
        deadline,
        cancelled,
    )?;
    if !has_head || head_oid.trim_end_matches(['\r', '\n']) != local_oid {
        return Ok(false);
    }
    let (status_ok, status_bytes) = run_bytes(
        &mut super::command(
            worktree,
            &[
                "status",
                "--porcelain=v1",
                "--untracked-files=no",
                "--ignore-submodules=none",
                "-z",
            ],
        ),
        deadline,
        cancelled,
        2 * 1024 * 1024,
    )?;
    if !status_ok || !status_bytes.is_empty() {
        return Ok(false);
    }
    if cancelled() {
        return Err(cancelled_error());
    }
    // Writes are never cancelled mid-flight so the index and refs stay intact.
    let mut merge = sheprd_client::new_command("git");
    merge.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.editor=true",
        "-c",
        "merge.ff=only",
        "-C",
        worktree,
        "merge",
        "--ff-only",
        "--quiet",
        upstream_oid,
    ]);
    let (ok, _) = run(&mut merge, deadline, &|| false)?;
    Ok(ok)
}

fn fast_forward_ref(
    common_dir: &str,
    branch: &str,
    local_oid: &str,
    upstream_oid: &str,
    deadline: Instant,
) -> crate::Result<bool> {
    let full_ref = format!("refs/heads/{branch}");
    // Compare-and-swap on `local_oid`: refuses if the branch moved meanwhile.
    // Writes are never cancelled mid-flight.
    let mut update = sheprd_client::new_command("git");
    update.args([
        "-c",
        "core.fsmonitor=false",
        "--git-dir",
        common_dir,
        "update-ref",
        "-m",
        "sheprd auto-pull",
        &full_ref,
        upstream_oid,
        local_oid,
    ]);
    let (ok, _) = run(&mut update, deadline, &|| false)?;
    Ok(ok)
}

fn cancelled_error() -> crate::Error {
    sheprd_github::Error::from(sheprd_github::pull_request::Error::Cancelled).into()
}

fn valid_remote_name(name: &str) -> bool {
    !name.is_empty() && name != "." && !name.starts_with('-') && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests;
