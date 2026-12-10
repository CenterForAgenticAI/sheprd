//! Whether Git ignores a path, so a secret is never one `git add .` away
//! from a commit: `git check-ignore`, run as a process with a bounded wait.

use super::Error;
use std::{
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// How often a running `git check-ignore` is polled.
const POLL: Duration = Duration::from_millis(10);

/// What Git says of a path under a worktree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tracking {
    /// Ignored: a commit would leave it out.
    Ignored,
    /// Not ignored, or already tracked: `git add .` would take it.
    NotIgnored,
    /// The root is in no Git repository, so nothing would commit it.
    NoRepository,
}

/// Asks Git whether `relative` under `root` is ignored, with `git`, a
/// command for the `git` program the caller built (on Windows, one that
/// opens no console window). Kills it after `limit`. Tracked files count as
/// not ignored, as `check-ignore` without `--no-index` reports them.
/// Blocking.
pub fn check_ignored(
    mut git: Command,
    root: &Path,
    relative: &Path,
    limit: Duration,
) -> Result<Tracking, Error> {
    if !root
        .ancestors()
        .any(|dir| std::fs::symlink_metadata(dir.join(".git")).is_ok())
    {
        return Ok(Tracking::NoRepository);
    }
    git.arg("-C")
        .arg(root)
        .args(["check-ignore", "-q", "--"])
        .arg(relative)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = git.spawn().map_err(Error::GitSpawn)?;
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(Error::GitSpawn)? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::GitTimeout);
        }
        thread::sleep(POLL);
    };
    match status.code() {
        Some(0) => Ok(Tracking::Ignored),
        Some(1) => Ok(Tracking::NotIgnored),
        code => Err(Error::GitFailed { code }),
    }
}
