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
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
};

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
        if let Some(repo) = repo_of(home, Path::new(root))
            && !survey.found.contains(&repo)
        {
            survey.found.push(repo);
        }
    }
    Ok(survey)
}

/// The repository behind `folder`: its main checkout, so every linked
/// worktree names the same one, by its folder under `home` and its
/// `origin`. `None` outside `home`, or without an `origin`.
pub(super) fn repo_of(home: &Path, folder: &Path) -> Option<Repo> {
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

/// What `git -C dir ARGS` prints, trimmed, when it succeeds.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.chars().any(char::is_control)).then(|| text.to_owned())
}
