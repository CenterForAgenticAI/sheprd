#![allow(clippy::unwrap_used)]

use super::*;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

fn git_in(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn configure(dir: &Path, hooks: &Path) {
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", hooks.to_str().unwrap()),
    ] {
        git_in(dir, &["config", key, value]);
    }
}

fn commit(dir: &Path, file: &str, text: &str, message: &str) -> String {
    std::fs::write(dir.join(file), text).unwrap();
    git_in(dir, &["add", file]);
    git_in(dir, &["commit", "-m", message]);
    git_in(dir, &["rev-parse", "HEAD"])
}

struct Fixture {
    _root: tempfile::TempDir,
    _hooks: tempfile::TempDir,
    remote: PathBuf,
    /// Separate clone that pushes new commits to `remote`.
    peer: PathBuf,
    /// Main checkout of the repository under test.
    main_tree: PathBuf,
    /// Linked worktree on `feature-checked-out`.
    linked_tree: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let hooks = tempfile::tempdir().unwrap();
        let remote = root.path().join("remote.git");
        let peer = root.path().join("peer");
        let main_tree = root.path().join("main");
        let linked_tree = root.path().join("wt-feature");
        std::fs::create_dir_all(&remote).unwrap();
        git_in(&remote, &["init", "--bare", "-b", "main"]);

        // Seed remote with `main`, `feature-checked-out`, and `feature-idle`.
        let status = Command::new("git")
            .args([
                "clone",
                "-c",
                "core.autocrlf=false",
                "--quiet",
                remote.to_str().unwrap(),
                peer.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
        configure(&peer, hooks.path());
        git_in(&peer, &["checkout", "-B", "main"]);
        commit(&peer, "base.txt", "v1\n", "initial");
        git_in(&peer, &["push", "-u", "origin", "main"]);

        git_in(&peer, &["checkout", "-b", "feature-checked-out"]);
        commit(&peer, "feat.txt", "f1\n", "feat 1");
        git_in(&peer, &["push", "-u", "origin", "feature-checked-out"]);

        git_in(&peer, &["checkout", "main"]);
        git_in(&peer, &["checkout", "-b", "feature-idle"]);
        commit(&peer, "idle.txt", "i1\n", "idle 1");
        git_in(&peer, &["push", "-u", "origin", "feature-idle"]);

        // Clone into `main_tree`, track all three branches, and add a linked worktree.
        let status = Command::new("git")
            .args([
                "clone",
                "-c",
                "core.autocrlf=false",
                "--quiet",
                remote.to_str().unwrap(),
                main_tree.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
        configure(&main_tree, hooks.path());
        git_in(&main_tree, &["checkout", "main"]);
        git_in(
            &main_tree,
            &["branch", "--track", "feature-idle", "origin/feature-idle"],
        );
        git_in(
            &main_tree,
            &[
                "worktree",
                "add",
                "--track",
                "-b",
                "feature-checked-out",
                linked_tree.to_str().unwrap(),
                "origin/feature-checked-out",
            ],
        );

        Self {
            _root: root,
            _hooks: hooks,
            remote,
            peer,
            main_tree,
            linked_tree,
        }
    }

    fn push_remote_commit(&self, branch: &str, file: &str, text: &str, message: &str) -> String {
        git_in(&self.peer, &["checkout", branch]);
        let oid = commit(&self.peer, file, text, message);
        git_in(&self.peer, &["push", "origin", branch]);
        oid
    }

    fn seed_main(&self) -> Input {
        Input {
            repo_key: Some(git_in(
                &self.main_tree,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )),
            branch: "main".into(),
            checkout: Some(self.main_tree.to_str().unwrap().to_owned()),
        }
    }
}

#[test]
fn pulls_main_linked_worktree_and_non_checked_out_branches() {
    let fixture = Fixture::new();
    let new_main = fixture.push_remote_commit("main", "base.txt", "v2\n", "main v2");
    let new_feat = fixture.push_remote_commit("feature-checked-out", "feat.txt", "f2\n", "feat v2");
    let new_idle = fixture.push_remote_commit("feature-idle", "idle.txt", "i2\n", "idle v2");

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert!(!outcome.fetch_failed);
    assert_eq!(outcome.skipped, 0);
    let mut pulled = outcome.pulled.clone();
    pulled.sort();
    assert_eq!(pulled, vec!["feature-checked-out", "feature-idle", "main"]);

    assert_eq!(git_in(&fixture.main_tree, &["rev-parse", "HEAD"]), new_main);
    assert_eq!(
        std::fs::read_to_string(fixture.main_tree.join("base.txt")).unwrap(),
        "v2\n"
    );
    assert_eq!(
        git_in(&fixture.linked_tree, &["rev-parse", "HEAD"]),
        new_feat
    );
    assert_eq!(
        std::fs::read_to_string(fixture.linked_tree.join("feat.txt")).unwrap(),
        "f2\n"
    );
    assert_eq!(
        git_in(
            &fixture.main_tree,
            &["rev-parse", "refs/heads/feature-idle"]
        ),
        new_idle
    );
}

#[test]
fn skips_dirty_worktree_while_pulling_clean_branches() {
    let fixture = Fixture::new();
    let old_main = git_in(&fixture.main_tree, &["rev-parse", "HEAD"]);
    fixture.push_remote_commit("main", "base.txt", "v2\n", "main v2");
    let new_feat = fixture.push_remote_commit("feature-checked-out", "feat.txt", "f2\n", "feat v2");

    // Dirty the main checkout with an unstaged edit on a tracked file.
    std::fs::write(fixture.main_tree.join("base.txt"), "local edit\n").unwrap();

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert_eq!(outcome.pulled, vec!["feature-checked-out"]);
    assert_eq!(outcome.skipped, 1);
    assert_eq!(git_in(&fixture.main_tree, &["rev-parse", "HEAD"]), old_main);
    assert_eq!(
        std::fs::read_to_string(fixture.main_tree.join("base.txt")).unwrap(),
        "local edit\n"
    );
    assert_eq!(
        git_in(&fixture.linked_tree, &["rev-parse", "HEAD"]),
        new_feat
    );
}

#[test]
fn skips_diverged_and_ahead_branches_without_rewriting_history() {
    let fixture = Fixture::new();
    let local_main = commit(&fixture.main_tree, "local.txt", "local\n", "local commit");
    fixture.push_remote_commit("main", "remote.txt", "remote\n", "remote commit");
    let new_idle = fixture.push_remote_commit("feature-idle", "idle.txt", "i2\n", "idle v2");

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert_eq!(outcome.pulled, vec!["feature-idle"]);
    assert_eq!(outcome.skipped, 1);
    assert_eq!(
        git_in(&fixture.main_tree, &["rev-parse", "HEAD"]),
        local_main
    );
    assert_eq!(
        git_in(
            &fixture.main_tree,
            &["rev-parse", "refs/heads/feature-idle"]
        ),
        new_idle
    );
}

#[test]
fn skips_busy_worktrees_by_path_and_by_branch_name() {
    let fixture = Fixture::new();
    let old_main = git_in(&fixture.main_tree, &["rev-parse", "HEAD"]);
    let old_feat = git_in(&fixture.linked_tree, &["rev-parse", "HEAD"]);
    fixture.push_remote_commit("main", "base.txt", "v2\n", "main v2");
    fixture.push_remote_commit("feature-checked-out", "feat.txt", "f2\n", "feat v2");
    let new_idle = fixture.push_remote_commit("feature-idle", "idle.txt", "i2\n", "idle v2");

    let busy_paths = vec![fixture.main_tree.to_str().unwrap().to_owned()];
    let busy_branches = vec!["feature-checked-out".to_owned()];
    let outcome =
        sync_repository(&fixture.seed_main(), &busy_paths, &busy_branches, &|| false).unwrap();
    assert_eq!(outcome.pulled, vec!["feature-idle"]);
    assert_eq!(outcome.skipped, 2);
    assert_eq!(git_in(&fixture.main_tree, &["rev-parse", "HEAD"]), old_main);
    assert_eq!(
        git_in(&fixture.linked_tree, &["rev-parse", "HEAD"]),
        old_feat
    );
    assert_eq!(
        git_in(
            &fixture.main_tree,
            &["rev-parse", "refs/heads/feature-idle"]
        ),
        new_idle
    );
}

#[test]
fn skips_worktree_with_in_progress_merge_or_rebase() {
    let fixture = Fixture::new();
    let old_main = git_in(&fixture.main_tree, &["rev-parse", "HEAD"]);
    fixture.push_remote_commit("main", "base.txt", "v2\n", "main v2");
    let git_dir = PathBuf::from(git_in(
        &fixture.main_tree,
        &["rev-parse", "--path-format=absolute", "--git-dir"],
    ));
    std::fs::write(git_dir.join("MERGE_HEAD"), &old_main).unwrap();

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert!(outcome.pulled.is_empty());
    assert_eq!(outcome.skipped, 1);
    assert_eq!(git_in(&fixture.main_tree, &["rev-parse", "HEAD"]), old_main);
}

#[test]
fn preserves_untracked_file_on_collision_and_allows_unrelated_untracked_file() {
    let fixture = Fixture::new();
    let old_main = git_in(&fixture.main_tree, &["rev-parse", "HEAD"]);
    fixture.push_remote_commit("main", "incoming.txt", "from remote\n", "add incoming");
    let new_feat = fixture.push_remote_commit("feature-checked-out", "feat.txt", "f2\n", "feat v2");

    // Colliding untracked file in `main` must not be overwritten.
    std::fs::write(fixture.main_tree.join("incoming.txt"), "precious\n").unwrap();
    // Unrelated untracked file in `linked_tree` must not block fast-forward.
    std::fs::write(fixture.linked_tree.join("notes.local"), "keep me\n").unwrap();

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert_eq!(outcome.pulled, vec!["feature-checked-out"]);
    assert_eq!(outcome.skipped, 1);
    assert_eq!(git_in(&fixture.main_tree, &["rev-parse", "HEAD"]), old_main);
    assert_eq!(
        std::fs::read_to_string(fixture.main_tree.join("incoming.txt")).unwrap(),
        "precious\n"
    );
    assert_eq!(
        git_in(&fixture.linked_tree, &["rev-parse", "HEAD"]),
        new_feat
    );
    assert_eq!(
        std::fs::read_to_string(fixture.linked_tree.join("notes.local")).unwrap(),
        "keep me\n"
    );
}

#[test]
fn preserves_ignored_file_when_incoming_commit_tracks_same_path() {
    let fixture = Fixture::new();
    let old_main = git_in(&fixture.main_tree, &["rev-parse", "HEAD"]);
    // Add `.gitignore` ignoring `secret.env` on main and pull it into main_tree.
    fixture.push_remote_commit("main", ".gitignore", "secret.env\n", "ignore secret");
    let after_ignore = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert_eq!(after_ignore.pulled, vec!["main"]);
    let head_with_ignore = git_in(&fixture.main_tree, &["rev-parse", "HEAD"]);
    assert_ne!(head_with_ignore, old_main);

    // Local ignored file in `main_tree`.
    std::fs::write(fixture.main_tree.join("secret.env"), "local secret\n").unwrap();

    // Remote force-adds `secret.env` into tracking.
    git_in(&fixture.peer, &["checkout", "main"]);
    std::fs::write(fixture.peer.join("secret.env"), "remote secret\n").unwrap();
    git_in(&fixture.peer, &["add", "-f", "secret.env"]);
    git_in(&fixture.peer, &["commit", "-m", "track secret.env"]);
    git_in(&fixture.peer, &["push", "origin", "main"]);

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert!(outcome.pulled.is_empty());
    assert_eq!(outcome.skipped, 1);
    assert_eq!(
        git_in(&fixture.main_tree, &["rev-parse", "HEAD"]),
        head_with_ignore
    );
    assert_eq!(
        std::fs::read_to_string(fixture.main_tree.join("secret.env")).unwrap(),
        "local secret\n"
    );
}

#[test]
fn skips_branch_owned_by_paused_rebase_on_detached_head() {
    let fixture = Fixture::new();
    // Create a local commit on `feature-checked-out` that conflicts with `main`,
    // then start a rebase onto `main` so the worktree pauses in detached HEAD
    // with `rebase-merge/head-name` naming `refs/heads/feature-checked-out`.
    fixture.push_remote_commit("main", "shared.txt", "from main\n", "main shared");
    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert_eq!(outcome.pulled, vec!["main"]);

    let branch_tip = commit(
        &fixture.linked_tree,
        "shared.txt",
        "from feature\n",
        "feature shared",
    );
    git_in(
        &fixture.linked_tree,
        &["push", "origin", "feature-checked-out"],
    );
    // Advance remote `feature-checked-out` so the local branch ref is strictly behind.
    git_in(&fixture.peer, &["fetch", "origin"]);
    git_in(&fixture.peer, &["checkout", "feature-checked-out"]);
    git_in(
        &fixture.peer,
        &["reset", "--hard", "origin/feature-checked-out"],
    );
    commit(&fixture.peer, "extra.txt", "extra\n", "remote extra");
    git_in(&fixture.peer, &["push", "origin", "feature-checked-out"]);

    // Start a conflicting rebase in `linked_tree` (expected to pause nonzero).
    let rebase = Command::new("git")
        .arg("-C")
        .arg(&fixture.linked_tree)
        .args(["rebase", "main"])
        .output()
        .unwrap();
    assert!(
        !rebase.status.success(),
        "rebase should pause on conflict in detached HEAD"
    );

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert!(outcome.pulled.is_empty());
    assert_eq!(outcome.skipped, 1);
    assert_eq!(
        git_in(
            &fixture.main_tree,
            &["rev-parse", "refs/heads/feature-checked-out"]
        ),
        branch_tip
    );
}

#[test]
fn rechecks_live_busy_state_after_fetch_before_merging() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let fixture = Fixture::new();
    let old_main = git_in(&fixture.main_tree, &["rev-parse", "HEAD"]);
    fixture.push_remote_commit("main", "base.txt", "v2\n", "main v2");

    // Simulate an agent becoming busy after the fetch completes, right before
    // the merge check runs.
    let became_busy = AtomicBool::new(false);
    let outcome = sync_repository_with(&fixture.seed_main(), &|| false, &|_, _, branch| {
        if branch == "main" {
            // First check sees idle, second check (right before merge) sees busy.
            became_busy.swap(true, Ordering::SeqCst)
        } else {
            false
        }
    })
    .unwrap();
    assert!(outcome.pulled.is_empty());
    assert_eq!(outcome.skipped, 1);
    assert_eq!(git_in(&fixture.main_tree, &["rev-parse", "HEAD"]), old_main);
}

#[test]
fn slow_in_flight_pass_is_not_requeued_or_redispatched_before_due() {
    let mut auto_pull = AutoPull::default();
    let t0 = Instant::now();
    let item = Checkout {
        input: Input {
            repo_key: Some("/fake/repo/.git".into()),
            branch: "main".into(),
            checkout: Some("/fake/repo".into()),
        },
        busy: false,
    };

    auto_pull.sync([item.clone()], t0);
    assert_eq!(auto_pull.queue.len(), 1);

    // Simulate the key being dispatched and remaining in flight past SCAN_INTERVAL.
    let key = auto_pull.queue.pop_front().unwrap();
    auto_pull.in_flight = Some((key.clone(), t0));

    auto_pull.sync([item.clone()], t0 + SCAN_INTERVAL + Duration::from_secs(2));
    assert!(
        auto_pull.queue.is_empty(),
        "in-flight repository must not be re-queued on later scans"
    );

    // Even if a stale entry were queued with a future `due`, `poll` must not dispatch it.
    auto_pull.in_flight = None;
    auto_pull.entries[0].due = t0 + REFRESH;
    auto_pull.queue.push_back(key);
    let pulled = auto_pull.poll(t0 + Duration::from_secs(5));
    assert!(pulled.is_empty());
    assert!(auto_pull.in_flight.is_none());
    assert!(auto_pull.queue.is_empty());
}

#[test]
fn stalled_worker_detaches_without_wedging_other_repositories() {
    let mut auto_pull = AutoPull::default();
    let t0 = Instant::now();
    let (requests, _incoming) = mpsc::sync_channel(1);
    let (_outgoing, results) = mpsc::sync_channel(1);
    let cancel = Arc::new(AtomicBool::new(false));

    auto_pull.entries.push(Entry {
        key: "/repo/a/.git".into(),
        seed: Input {
            repo_key: Some("/repo/a/.git".into()),
            branch: "main".into(),
            checkout: Some("/repo/a".into()),
        },
        due: t0,
    });
    auto_pull.worker = Some(Worker {
        cancel: cancel.clone(),
        requests,
        results,
    });
    auto_pull.in_flight = Some(("/repo/a/.git".into(), t0));

    // Before WORKER_STALL_TIMEOUT, the in-flight worker stays attached.
    assert!(auto_pull.poll(t0 + Duration::from_secs(60)).is_empty());
    assert!(auto_pull.worker.is_some());
    assert!(auto_pull.in_flight.is_some());
    assert!(!cancel.load(Ordering::Relaxed));

    // Past WORKER_STALL_TIMEOUT, the wedged worker detaches and backs off the repo.
    let after = t0 + WORKER_STALL_TIMEOUT;
    assert!(auto_pull.poll(after).is_empty());
    assert!(auto_pull.worker.is_none());
    assert!(auto_pull.in_flight.is_none());
    assert!(cancel.load(Ordering::Relaxed));
    assert_eq!(auto_pull.entries[0].due, after + ERROR_BACKOFF);
}

#[test]
fn skips_branches_without_upstream_and_reports_unreachable_remote() {
    let fixture = Fixture::new();
    git_in(&fixture.main_tree, &["branch", "local-only"]);
    // Point origin at a nonexistent path so fetch fails cleanly.
    let missing = fixture.remote.with_file_name("does-not-exist.git");
    git_in(
        &fixture.main_tree,
        &["remote", "set-url", "origin", missing.to_str().unwrap()],
    );

    let outcome = sync_repository(&fixture.seed_main(), &[], &[], &|| false).unwrap();
    assert!(outcome.fetch_failed);
    assert!(outcome.pulled.is_empty());
}

#[test]
fn scheduler_deduplicates_worktrees_and_polls_worker() {
    let fixture = Fixture::new();
    let new_main = fixture.push_remote_commit("main", "base.txt", "v2\n", "main v2");
    let repo_key = git_in(
        &fixture.main_tree,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    );
    let mut auto_pull = AutoPull::default();
    let now = Instant::now();
    auto_pull.sync(
        [
            Checkout {
                input: Input {
                    repo_key: Some(repo_key.clone()),
                    branch: "main".into(),
                    checkout: Some(fixture.main_tree.to_str().unwrap().to_owned()),
                },
                busy: false,
            },
            Checkout {
                input: Input {
                    repo_key: Some(repo_key),
                    branch: "feature-checked-out".into(),
                    checkout: Some(fixture.linked_tree.to_str().unwrap().to_owned()),
                },
                busy: true,
            },
        ],
        now,
    );
    assert_eq!(auto_pull.entries.len(), 1);
    assert_eq!(
        auto_pull.live_busy.lock().unwrap().branches,
        vec![(
            auto_pull.entries[0].key.clone(),
            "feature-checked-out".into()
        )]
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pulled = Vec::new();
    while Instant::now() < deadline {
        pulled = auto_pull.poll(Instant::now());
        if !pulled.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(pulled.len(), 1);
    assert_eq!(pulled[0].branches, vec!["main"]);
    assert_eq!(git_in(&fixture.main_tree, &["rev-parse", "HEAD"]), new_main);
    auto_pull.reset();
    assert!(auto_pull.entries.is_empty());
}

#[test]
fn strips_windows_verbatim_drive_and_unc_prefixes() {
    use ops::strip_windows_verbatim_prefix;

    assert_eq!(
        strip_windows_verbatim_prefix(
            r"\\?\C:\Users\runneradmin\AppData\Local\Temp\.tmp123\main\.git"
        ),
        r"C:\Users\runneradmin\AppData\Local\Temp\.tmp123\main\.git"
    );
    assert_eq!(
        strip_windows_verbatim_prefix(r"\\?\d:\repo\.git"),
        r"d:\repo\.git"
    );
    assert_eq!(strip_windows_verbatim_prefix(r"\\?\C:\"), r"C:\");
    assert_eq!(
        strip_windows_verbatim_prefix(r"\\?\UNC\server\share"),
        r"\\server\share"
    );
    assert_eq!(
        strip_windows_verbatim_prefix(r"\\?\UNC\server\share\repo\.git"),
        r"\\server\share\repo\.git"
    );

    for unchanged in [
        r"\\?\GLOBALROOT\Device\HarddiskVolume1\repo\.git",
        r"\\?\Volume{00000000-0000-0000-0000-000000000000}\repo\.git",
        r"\\?\C:",
        r"\\?\UNC\",
        r"\\?\UNC\server",
        r"\\?\UNC\server\",
        r"\\?\UNC\\share",
        r"\\?\UNC\server\\repo",
        r"C:\Users\dev\repo\.git",
        r"\\server\share\repo\.git",
        "/tmp/repo/.git",
        "",
    ] {
        assert_eq!(
            strip_windows_verbatim_prefix(unchanged),
            unchanged,
            "{unchanged}"
        );
    }
}

#[test]
fn resolve_common_dir_strips_verbatim_prefix_and_accepts_canonical_repo_key() {
    let fixture = Fixture::new();
    let common = resolve_common_dir(
        &fixture.seed_main(),
        Instant::now() + LOCAL_TIMEOUT,
        &|| false,
    )
    .unwrap();
    assert!(
        !common.starts_with(r"\\?\"),
        "common_dir must not keep Windows verbatim prefix: {common}"
    );
    let expected = std::fs::canonicalize(fixture.main_tree.join(".git")).unwrap();
    assert_eq!(std::fs::canonicalize(&common).unwrap(), expected);

    let key_only = Input {
        repo_key: Some(expected.to_str().unwrap().to_owned()),
        branch: "main".into(),
        checkout: None,
    };
    let from_key =
        resolve_common_dir(&key_only, Instant::now() + LOCAL_TIMEOUT, &|| false).unwrap();
    assert_eq!(from_key, common);
}
