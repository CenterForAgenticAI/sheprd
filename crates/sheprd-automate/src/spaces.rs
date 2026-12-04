//! `for_each = "space"` runs: which spaces (Herdr workspaces) a run goes
//! through. A space is a Herdr 1 workspace; Herdr 2 keeps its spaces in the
//! app, where the daemon cannot open tabs.

use crate::{agents, drive::Drive, herdr::Workspace, pr_gate::MAX_PASSES, steps::Error};
use sheprd_automation::SpaceValues;
use std::path::{Path, PathBuf};

/// The spaces a run goes through, the ids asked for that are not open, and
/// those past [`MAX_PASSES`], which it does not go through either.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Spaces {
    pub passes: Vec<SpaceValues>,
    pub missing: Vec<String>,
    pub over_limit: Vec<String>,
}

/// The spaces `wanted` names, in its order, or, with none named, every
/// space of `repo` (every space at all for a personal script), at most
/// [`MAX_PASSES`] either way.
pub fn passes(
    drive: &Drive,
    repo: Option<&Path>,
    wanted: Option<&[String]>,
) -> Result<Spaces, Error> {
    let Drive::Herdr(herdr) = drive else {
        return Err(Error::SpacesNeedHerdr);
    };
    herdr.ensure_server()?;
    Ok(choose(herdr.list_workspaces()?, repo, wanted))
}

fn choose(open: Vec<Workspace>, repo: Option<&Path>, wanted: Option<&[String]>) -> Spaces {
    let mut spaces = Spaces::default();
    match wanted {
        Some(wanted) => {
            for id in wanted {
                match open.iter().find(|workspace| workspace.id == *id) {
                    Some(workspace) => spaces.passes.push(values(workspace)),
                    None => spaces.missing.push(id.clone()),
                }
            }
        }
        None => {
            let common = repo.and_then(agents::git_common_dir);
            spaces.passes = open
                .iter()
                .filter(|workspace| match (repo, &common) {
                    (None, _) => true,
                    (Some(_), Some(common)) => workspace
                        .repo_key
                        .as_deref()
                        .map(canonical)
                        .is_some_and(|key| key == *common),
                    (Some(_), None) => false,
                })
                .map(values)
                .collect();
        }
    }
    if spaces.passes.len() > MAX_PASSES {
        spaces.over_limit = spaces
            .passes
            .split_off(MAX_PASSES)
            .into_iter()
            .map(|space| space.id)
            .collect();
    }
    spaces
}

fn canonical(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

fn values(workspace: &Workspace) -> SpaceValues {
    let path = workspace.path.clone().unwrap_or_default();
    SpaceValues {
        id: workspace.id.clone(),
        name: if workspace.label.is_empty() {
            workspace.id.clone()
        } else {
            workspace.label.clone()
        },
        branch: workspace
            .path
            .as_deref()
            .and_then(|path| agents::git_branch(Path::new(path)))
            .unwrap_or_default(),
        path,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
