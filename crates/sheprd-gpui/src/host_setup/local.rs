//! Reading this computer, which says what every host should have: the
//! coding agents it can run and the repositories behind the folders the
//! window shows. It runs programs directly rather than a shell script, so it
//! reads a Windows computer as it does any other.

use super::{
    plan::Repo,
    recipe,
    survey::{MAX_REPOS, MAX_ROOTS, Survey},
};
use crate::{cloud_setup::Agent, teleport::Host};
use sheprd_client::ConnectTarget;
use std::{
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// A local Git query answers within this, or its folder is skipped.
const GIT_IDLE: Duration = Duration::from_secs(10);

/// The agents this computer has, and the repositories behind `roots` that
/// sit under `home`. Blocks.
pub(super) fn survey(
    home: &Path,
    roots: &[String],
    cancelled: &AtomicBool,
) -> Result<Survey, sheprd_client::Error> {
    let local =
        Host::new(&ConnectTarget::Local).map_err(|_| sheprd_client::Error::ScriptUnsupported)?;
    let programs: Vec<&str> = Agent::ALL.iter().map(|a| recipe::program(*a)).collect();
    let installed = local.installed_programs(&programs, cancelled)?;
    let mut survey = Survey {
        agents: (Agent::ALL.iter().copied())
            .filter(|agent| {
                installed
                    .iter()
                    .any(|found| found == recipe::program(*agent))
            })
            .collect(),
        ..Survey::default()
    };
    for root in roots.iter().take(MAX_ROOTS) {
        if cancelled.load(Ordering::Acquire) {
            return Err(sheprd_client::Error::ScriptCancelled);
        }
        if survey.found.len() >= MAX_REPOS {
            break;
        }
        if let Some(repo) = repo_of(&local, home, Path::new(root), cancelled)
            && !survey.found.contains(&repo)
        {
            survey.found.push(repo);
        }
    }
    Ok(survey)
}

/// The repository behind `folder`: its main checkout, so every linked
/// worktree names the same one, by its folder under `home` and its
/// `origin`. `None` outside `home`, or without an `origin`. Git is the
/// one `local` finds, on the login shell's `PATH` as agents are.
pub(super) fn repo_of(
    local: &Host,
    home: &Path,
    folder: &Path,
    cancelled: &AtomicBool,
) -> Option<Repo> {
    let git = |dir: &Path, args: &[&str]| git(local, dir, args, cancelled);
    let common = git(
        folder,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let common = PathBuf::from(common);
    if common.file_name()? != ".git" {
        return None;
    }
    let top = common.parent()?;
    let url = git(top, &["remote", "get-url", "origin"])?;
    let relative = top.strip_prefix(home).ok()?;
    let parts = relative
        .components()
        .map(|part| match part {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<&str>>>()?;
    if parts.is_empty() || url.is_empty() || parts.iter().any(|part| part.contains('/')) {
        return None;
    }
    Some(Repo {
        // Hosts take the folder in `/` form, whatever this computer uses.
        path: parts.join("/"),
        url,
    })
}

/// What `git -C dir ARGS` prints, trimmed, when it succeeds within the
/// query bounds.
fn git(local: &Host, dir: &Path, args: &[&str], cancelled: &AtomicBool) -> Option<String> {
    let mut command = local.local_command("git");
    command.arg("-C").arg(dir).args(args);
    let output = Host::capture_command(command, GIT_IDLE, cancelled).ok()?;
    let text = String::from_utf8(output).ok()?;
    let text = text.trim();
    (!text.chars().any(char::is_control)).then(|| text.to_owned())
}
