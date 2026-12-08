//! The commits a new checkout can start from: the checkout's `HEAD` and every
//! local branch's tip, each with its full commit hash, so the new worktree
//! dialog creates from exactly the commit it shows. Read from the
//! repository's own refs off the UI thread; nothing is fetched.

use super::model::branch_name;
use crate::pull_request::{Input, clean, repository_key, run};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);
/// Whether the branch is the one `HEAD` names, its ref, and its commit.
const FORMAT: &str = "--format=%(HEAD)%00%(refname)%00%(objectname)";
/// The digits a shortened hash shows, as GitHub shows them.
const SHORT: usize = 7;

/// A commit's full object name: 40 hexadecimal digits for SHA-1, 64 for
/// SHA-256. Only [`Commit::parse`] makes one, so a ref name or a shortened
/// hash can never be sent as a base by mistake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Commit(String);

impl Commit {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        (matches!(text.len(), 40 | 64)
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
        .then(|| Self(text.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The hash as the dialog shows it, never as it is sent.
    pub(crate) fn short(&self) -> &str {
        self.0.get(..SHORT).unwrap_or(&self.0)
    }
}

/// A local branch and the commit it points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tip {
    pub name: String,
    pub commit: Commit,
}

/// What a new checkout of the repository can start from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bases {
    /// The commit `HEAD` names; none in a repository without commits.
    pub head: Option<Commit>,
    /// The branch `HEAD` names; none while it is detached.
    pub head_branch: Option<String>,
    /// Every local branch, by name, whether or not a checkout has it.
    pub branches: Vec<Tip>,
}

/// The bases of `input`'s repository, read on `target`'s host.
pub(crate) fn list_on(
    target: &sheprd_client::ConnectTarget,
    input: &Input,
    cancelled: &AtomicBool,
) -> crate::Result<Bases> {
    if !target.is_remote() {
        return list(input, &|| cancelled.load(Ordering::Acquire));
    }
    let host = sheprd_remote::work::host_for_kept(target)?;
    list_from_host(&host, input, cancelled)
}

fn list(input: &Input, cancelled: &impl Fn() -> bool) -> crate::Result<Bases> {
    let deadline = Instant::now() + TIMEOUT;
    if crate::demo::active() {
        return demo_bases(input, deadline, cancelled);
    }
    // A named checkout reads its own `HEAD`: a linked checkout's differs
    // from the main checkout's, which the common directory holds.
    let place = match &input.checkout {
        Some(checkout) => ["-C".to_owned(), checkout.clone()],
        None => [
            "--git-dir".to_owned(),
            repository_key(input, deadline, cancelled)?,
        ],
    };
    if !Path::new(&place[1]).is_absolute() {
        return Err(sheprd_github::pull_request::Error::AbsolutePath.into());
    }
    let git = |args: &[&str]| {
        let mut command = sheprd_client::new_command("git");
        command
            .args(["-c", "core.fsmonitor=false"])
            .args(&place)
            .args(args);
        run(&mut command, deadline, cancelled)
    };
    let (ok, output) = git(&["for-each-ref", FORMAT, "refs/heads"])?;
    if !ok {
        return Err(sheprd_vcs::Error::from(crate::git::Error::Failed {
            operation: "list branches", // i18n: data
            details: clean(output.trim()),
        })
        .into());
    }
    let mut bases = parse(&output);
    if bases.head.is_none() {
        let (ok, output) = git(&["rev-parse", "-q", "--verify", "HEAD^{commit}"])?;
        bases.head = ok.then(|| Commit::parse(&output)).flatten();
    }
    Ok(bases)
}

fn demo_bases(
    input: &Input,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Bases> {
    let key = repository_key(input, deadline, cancelled)?;
    let git_dir = Path::new(&key);
    let head_branch = std::fs::read_to_string(git_dir.join("HEAD"))
        .ok()
        .and_then(|s| s.trim().strip_prefix("ref: refs/heads/").map(str::to_owned));
    let mut branches = Vec::new();
    let mut head = None;
    collect_demo_tips(&git_dir.join("refs").join("heads"), "", &mut branches);
    if let Some(name) = &head_branch {
        head = branches
            .iter()
            .find(|tip| &tip.name == name)
            .map(|tip| tip.commit.clone());
    }
    Ok(Bases {
        head,
        head_branch,
        branches,
    })
}

fn collect_demo_tips(dir: &Path, prefix: &str, out: &mut Vec<Tip>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let full = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let path = entry.path();
        if path.is_dir() {
            collect_demo_tips(&path, &full, out);
        } else if let Ok(text) = std::fs::read_to_string(&path)
            && let Some(commit) = Commit::parse(&text)
        {
            out.push(Tip { name: full, commit });
        }
    }
}

/// The kept workspace's bases on its own host, once the saved common
/// directory is verified there.
fn list_from_host(
    host: &sheprd_remote::teleport::Host,
    input: &Input,
    cancelled: &AtomicBool,
) -> crate::Result<Bases> {
    let checkout = input
        .checkout
        .as_deref()
        .ok_or(crate::Error::StaleWorkspace)?;
    let identity = sheprd_remote::work::identity(host, checkout, cancelled)?;
    if input.repo_key.as_deref() != Some(identity.key.as_str()) {
        return Err(crate::Error::StaleWorkspace);
    }
    let git = |args: &[&str]| sheprd_remote::work::git(host, checkout, args, cancelled);
    let output = git(&[
        "-c",
        "core.fsmonitor=false",
        "for-each-ref",
        FORMAT,
        "refs/heads",
    ])?;
    let mut bases = parse(&output);
    if bases.head.is_none() {
        // Git refuses only a `HEAD` with no commit, which has no base to offer.
        bases.head = git(&["rev-parse", "-q", "--verify", "HEAD^{commit}"])
            .ok()
            .and_then(|output| Commit::parse(&output));
    }
    Ok(bases)
}

/// `for-each-ref` lines as bases, branches by name regardless of case. A
/// line that is not a branch with a full commit is left out.
pub(super) fn parse(output: &str) -> Bases {
    let mut bases = Bases::default();
    for line in output.lines() {
        let mut fields = line.split('\0');
        let (Some(head), Some(name), Some(commit)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Some(name), Some(commit)) = (
            name.strip_prefix("refs/heads/").and_then(branch_name),
            Commit::parse(commit),
        ) else {
            continue;
        };
        if head == "*" {
            bases.head = Some(commit.clone());
            bases.head_branch = Some(name.clone());
        }
        bases.branches.push(Tip { name, commit });
    }
    bases
        .branches
        .sort_by_cached_key(|tip| (tip.name.to_lowercase(), tip.name.clone()));
    bases
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
