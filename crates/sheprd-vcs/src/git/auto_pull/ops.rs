//! Low-level Git commands for background auto-pull.
//!
//! Read-only inspection and network fetches run through [`run`] / [`run_bytes`]
//! with deadlines and cooperative cancellation. Local write commands (`merge`
//! and `update-ref`) run through [`run_write`], which never kills Git mid-write
//! so a slow checkout or Git LFS download cannot leave partially updated files
//! or a stale index lock behind.

use super::super::{Error, command};
use sheprd_github::pull_request::{Input, clean, run, run_bytes};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};

/// Maximum number of local branches inspected in one repository pass.
const BRANCH_LIMIT: usize = 256;
/// Maximum bytes read from small Git state files such as `rebase-merge/head-name`.
const MAX_STATE_BYTES: u64 = 4096;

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

#[derive(Clone, Debug)]
pub(super) struct LocalBranch {
    pub(super) name: String,
    pub(super) local_oid: String,
    pub(super) upstream_ref: String,
    pub(super) remote: String,
}

#[derive(Clone, Debug)]
pub(super) struct Worktree {
    pub(super) path: String,
    pub(super) bare: bool,
    pub(super) prunable: bool,
}

/// Registered worktrees and any branch names currently owned by an active
/// detached-HEAD rebase or bisect across those worktrees.
#[derive(Default)]
pub(super) struct WorktreeScan {
    pub(super) by_branch: HashMap<String, Vec<Worktree>>,
    pub(super) in_progress_branches: HashSet<String>,
}

pub(super) fn cancelled_error() -> crate::Error {
    sheprd_github::Error::from(sheprd_github::pull_request::Error::Cancelled).into()
}

pub(super) fn valid_remote_name(name: &str) -> bool {
    !name.is_empty() && name != "." && !name.starts_with('-') && !name.chars().any(char::is_control)
}

/// Strip a Windows verbatim path prefix (`\\?\` for drive paths, `\\?\UNC\` for
/// UNC shares) so canonicalized paths can be passed to Git for Windows, which
/// rejects `\\?\` paths.
///
/// Verbatim forms without an equivalent plain Win32 path (such as
/// `\\?\GLOBALROOT\...`, `\\?\Volume{...}\...`, or malformed prefixes) are
/// returned unchanged.
#[cfg(any(windows, test))]
pub(super) fn strip_windows_verbatim_prefix(path: &str) -> Cow<'_, str> {
    let Some(rest) = path.strip_prefix(r"\\?\") else {
        return Cow::Borrowed(path);
    };
    if let Some(unc) = rest.strip_prefix(r"UNC\") {
        if let Some((server, after_server)) = unc.split_once('\\')
            && !server.is_empty()
            && !after_server.is_empty()
            && !after_server.starts_with('\\')
        {
            return Cow::Owned(format!(r"\\{unc}"));
        }
        return Cow::Borrowed(path);
    }
    let bytes = rest.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return Cow::Borrowed(rest);
    }
    Cow::Borrowed(path)
}

fn git_path(path: &str) -> Cow<'_, str> {
    #[cfg(windows)]
    {
        strip_windows_verbatim_prefix(path)
    }
    #[cfg(not(windows))]
    {
        Cow::Borrowed(path)
    }
}

pub(super) fn resolve_common_dir(
    seed: &Input,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<String> {
    let mut cmd = sheprd_client::new_command("git");
    cmd.args(["-c", "core.fsmonitor=false", "--no-optional-locks"]);
    if let Some(checkout) = seed.checkout.as_deref().filter(|path| !path.is_empty()) {
        if !Path::new(checkout).is_absolute() {
            return Err(sheprd_github::Error::from(
                sheprd_github::pull_request::Error::AbsolutePath,
            )
            .into());
        }
        let checkout = git_path(checkout);
        cmd.args(["-C", checkout.as_ref()]);
    } else if let Some(key) = seed.repo_key.as_deref().filter(|key| !key.is_empty()) {
        if !Path::new(key).is_absolute() {
            return Err(sheprd_github::Error::from(
                sheprd_github::pull_request::Error::AbsolutePath,
            )
            .into());
        }
        let key = git_path(key);
        cmd.args(["--git-dir", key.as_ref()]);
    } else {
        return Err(Error::NoCheckout.into());
    }
    cmd.args(["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let (ok, output) = run(&mut cmd, deadline, cancelled)?;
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
        .and_then(|path| {
            let text = path.to_str()?;
            let stripped = git_path(text);
            // Git for Windows rejects verbatim `\\?\` paths; if canonicalization
            // yielded a verbatim form with no plain Win32 equivalent (such as
            // `\\?\GLOBALROOT\...` or `\\?\Volume{...}\...`), fall back to Git's
            // own resolved output.
            if cfg!(windows) && stripped.starts_with(r"\\?\") {
                return None;
            }
            Some(stripped.into_owned())
        })
        .unwrap_or_else(|| raw.to_owned());
    Ok(canonical)
}

fn read_git_dir_cmd(common_dir: &str, args: &[&str]) -> Command {
    let mut cmd = sheprd_client::new_command("git");
    cmd.args([
        "-c",
        "core.fsmonitor=false",
        "--no-optional-locks",
        "--git-dir",
        common_dir,
    ])
    .args(args);
    cmd
}

pub(super) fn list_local_branches(
    common_dir: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Vec<LocalBranch>> {
    let count = format!("--count={BRANCH_LIMIT}");
    let mut cmd = read_git_dir_cmd(
        common_dir,
        &[
            "for-each-ref",
            &count,
            "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:remotename)",
            "--",
            "refs/heads",
        ],
    );
    let (ok, output) = run(&mut cmd, deadline, cancelled)?;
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

pub(super) fn resolve_remote_refs(
    common_dir: &str,
    refs: &[&str],
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<HashMap<String, String>> {
    let mut args = vec!["for-each-ref", "--format=%(refname)%00%(objectname)", "--"];
    args.extend_from_slice(refs);
    let mut cmd = read_git_dir_cmd(common_dir, &args);
    let (ok, output) = run(&mut cmd, deadline, cancelled)?;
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

pub(super) fn fetch_remote(
    common_dir: &str,
    remote: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    let mut cmd = sheprd_client::new_command("git");
    cmd.args([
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
    let (ok, _) = run(&mut cmd, deadline, cancelled)?;
    Ok(ok)
}

pub(super) fn list_worktrees(
    common_dir: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<WorktreeScan> {
    let mut cmd = read_git_dir_cmd(common_dir, &["worktree", "list", "--porcelain", "-z"]);
    let (ok, output) = run(&mut cmd, deadline, cancelled)?;
    if !ok {
        return Err(Error::Failed {
            operation: "list worktrees",
            details: clean(output.trim()),
        }
        .into());
    }
    let mut scan = WorktreeScan::default();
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
            scan.by_branch.entry(branch).or_default().push(Worktree {
                path: path.to_owned(),
                bare,
                prunable,
            });
        } else if !bare && !prunable && Path::new(path).is_dir() {
            // Detached HEAD worktrees can be mid-rebase or mid-bisect on a
            // named local branch. Exclude those branches from direct ref
            // updates so Git's paused operation keeps its expected target ref.
            collect_in_progress_branches(
                path,
                &mut scan.in_progress_branches,
                deadline,
                cancelled,
            )?;
        }
    }
    Ok(scan)
}

fn collect_in_progress_branches(
    worktree: &str,
    branches: &mut HashSet<String>,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<()> {
    let mut cmd = command(
        worktree,
        &["rev-parse", "--path-format=absolute", "--git-dir"],
    );
    let (ok, output) = run(&mut cmd, deadline, cancelled)?;
    if !ok {
        return Ok(());
    }
    let git_dir = Path::new(output.trim_end_matches(['\r', '\n']));
    for rel in [
        "rebase-merge/head-name",
        "rebase-apply/head-name",
        "BISECT_START",
    ] {
        let Some(text) = read_small(&git_dir.join(rel)) else {
            continue;
        };
        let trimmed = text.trim();
        let name = trimmed.strip_prefix("refs/heads/").unwrap_or(trimmed);
        if !name.is_empty() && name != "detached HEAD" {
            branches.insert(name.to_owned());
        }
    }
    Ok(())
}

fn read_small(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_STATE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub(super) fn is_ancestor(
    common_dir: &str,
    older: &str,
    newer: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    let mut cmd = read_git_dir_cmd(common_dir, &["merge-base", "--is-ancestor", older, newer]);
    let (ok, _) = run(&mut cmd, deadline, cancelled)?;
    Ok(ok)
}

fn in_progress_operation(
    worktree: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    let mut cmd = command(
        worktree,
        &["rev-parse", "--path-format=absolute", "--git-dir"],
    );
    let (ok, output) = run(&mut cmd, deadline, cancelled)?;
    if !ok {
        return Ok(true);
    }
    let git_dir = Path::new(output.trim_end_matches(['\r', '\n']));
    Ok(IN_PROGRESS_MARKERS
        .iter()
        .any(|marker| git_dir.join(marker).exists()))
}

pub(super) fn fast_forward_worktree(
    worktree: &str,
    branch: &str,
    local_oid: &str,
    upstream_oid: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
    is_busy: &impl Fn(&str, &str) -> bool,
) -> crate::Result<bool> {
    if in_progress_operation(worktree, deadline, cancelled)? {
        return Ok(false);
    }
    let (on_branch, current_ref) = run(
        &mut command(worktree, &["symbolic-ref", "--quiet", "HEAD"]),
        deadline,
        cancelled,
    )?;
    if !on_branch || current_ref.trim_end_matches(['\r', '\n']) != format!("refs/heads/{branch}") {
        return Ok(false);
    }
    let (has_head, head_oid) = run(
        &mut command(worktree, &["rev-parse", "--verify", "HEAD"]),
        deadline,
        cancelled,
    )?;
    if !has_head || head_oid.trim_end_matches(['\r', '\n']) != local_oid {
        return Ok(false);
    }
    let (status_ok, status_bytes) = run_bytes(
        &mut command(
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
    if is_busy(worktree, branch) {
        return Ok(false);
    }
    // Never kill Git while updating the working tree and index. `--no-overwrite-ignore`
    // ensures ignored local files are preserved if an incoming commit starts tracking them.
    let mut merge = sheprd_client::new_command("git");
    merge.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.editor=true",
        "-c",
        "merge.ff=only",
        "-c",
        "credential.interactive=never",
        "-C",
        worktree,
        "merge",
        "--ff-only",
        "--quiet",
        "--no-overwrite-ignore",
        upstream_oid,
    ]);
    run_write(&mut merge, "fast-forward worktree")
}

pub(super) fn fast_forward_ref(
    common_dir: &str,
    branch: &str,
    local_oid: &str,
    upstream_oid: &str,
) -> crate::Result<bool> {
    let full_ref = format!("refs/heads/{branch}");
    // Compare-and-swap on `local_oid`: refuses if the branch moved meanwhile.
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
    run_write(&mut update, "fast-forward branch ref")
}

/// Run a local Git write command to completion without a kill deadline, so a
/// slow checkout or Git LFS smudge filter cannot leave half-written files or a
/// stale lock behind. Non-interactive env flags and null stdio ensure Git never
/// blocks on a terminal prompt or pipe buffer.
fn run_write(cmd: &mut Command, operation: &'static str) -> crate::Result<bool> {
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    let status = cmd
        .current_dir("/")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|source| Error::Process { operation, source })?;
    Ok(status.success())
}
