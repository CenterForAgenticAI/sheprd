//! The repositories a sample can be added to: one per repository, however
//! many worktrees of it are open, so the picker lists `herdr-gpui` once and
//! not each of its agents' checkouts.

use super::super::Machine;
use crate::dropdown::Choice;
use sheprd_client::protocol::ClientShellWorkspace;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RepoTarget {
    pub(super) machine: Machine,
    pub(super) host_label: String,
    /// The repository's main checkout, where samples are copied.
    pub(super) repo: String,
    /// Linked worktrees of it, whose scripts count as this repository's.
    pub(super) checkouts: Vec<String>,
}

impl RepoTarget {
    /// The repository's folder name.
    pub(super) fn name(&self) -> &str {
        Path::new(&self.repo)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.repo)
    }

    /// Whether `path` is this repository or one of its worktrees.
    pub(super) fn holds(&self, path: &str) -> bool {
        let path = trim(path);
        path == self.repo || self.checkouts.iter().any(|checkout| checkout == path)
    }
}

/// The checkout a workspace works in, and the main checkout of its
/// repository: the same path unless the workspace is a linked worktree.
pub(super) fn workspace_checkout(workspace: &ClientShellWorkspace) -> Option<(&str, &str)> {
    let cwd = trim(&workspace.new_workspace_cwd);
    if cwd.is_empty() {
        return None;
    }
    let root = workspace
        .worktree
        .as_ref()
        .filter(|tree| tree.is_linked_worktree)
        .and_then(|tree| {
            tree.key
                .strip_suffix("/.git")
                .or_else(|| tree.key.strip_suffix("\\.git"))
        })
        .filter(|root| Path::new(root).is_absolute())
        .unwrap_or(cwd);
    Some((cwd, root))
}

/// Collects targets: open checkouts first, so a registered path that is one
/// of their worktrees folds into its repository.
#[derive(Default)]
pub(super) struct Targets {
    list: Vec<RepoTarget>,
    focused: Option<(Machine, String)>,
}

impl Targets {
    pub(super) fn checkout(
        &mut self,
        machine: &Machine,
        host_label: &str,
        path: &str,
        root: &str,
        focused: bool,
    ) {
        let (path, root) = (trim(path), trim(root));
        if root.is_empty() {
            return;
        }
        let index = self.entry(machine, host_label, root);
        if path != root && !self.list[index].checkouts.iter().any(|known| known == path) {
            self.list[index].checkouts.push(path.to_owned());
        }
        if focused {
            self.focused = Some((machine.clone(), root.to_owned()));
        }
    }

    /// A repository the host reports, such as a registered one or a script's.
    pub(super) fn repo(&mut self, machine: &Machine, host_label: &str, path: &str) {
        let path = trim(path);
        if path.is_empty()
            || self
                .list
                .iter()
                .any(|target| target.machine == *machine && target.holds(path))
        {
            return;
        }
        self.entry(machine, host_label, path);
    }

    fn entry(&mut self, machine: &Machine, host_label: &str, root: &str) -> usize {
        if let Some(index) = self
            .list
            .iter()
            .position(|target| target.machine == *machine && target.repo == root)
        {
            return index;
        }
        self.list.push(RepoTarget {
            machine: machine.clone(),
            host_label: host_label.to_owned(),
            repo: root.to_owned(),
            checkouts: Vec::new(),
        });
        self.list.len() - 1
    }

    /// The targets by name, and the one the focused workspace belongs to.
    pub(super) fn finish(mut self) -> (Vec<RepoTarget>, Option<usize>) {
        self.list.sort_by(|a, b| {
            a.name()
                .to_lowercase()
                .cmp(&b.name().to_lowercase())
                .then_with(|| a.host_label.cmp(&b.host_label))
                .then_with(|| a.repo.cmp(&b.repo))
        });
        let focused = self.focused.and_then(|(machine, repo)| {
            self.list
                .iter()
                .position(|target| target.machine == machine && target.repo == repo)
        });
        (self.list, focused)
    }
}

/// The picker's rows: each repository's name, with its host when the list
/// spans hosts, or its path when two share a name on one host.
pub(super) fn choices(targets: &[RepoTarget]) -> Vec<Choice> {
    let many_hosts = targets
        .iter()
        .any(|target| target.machine != targets[0].machine);
    targets
        .iter()
        .map(|target| {
            let twin = targets.iter().any(|other| {
                other.machine == target.machine
                    && other.repo != target.repo
                    && other.name() == target.name()
            });
            let detail = if twin {
                Some(target.repo.clone())
            } else if many_hosts {
                Some(target.host_label.clone())
            } else {
                None
            };
            Choice {
                label: target.name().to_owned().into(),
                detail: detail.map(Into::into),
            }
        })
        .collect()
}

fn trim(path: &str) -> &str {
    let path = path.trim();
    match path.trim_end_matches(['/', '\\']) {
        "" => path,
        trimmed => trimmed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktrees_fold_into_their_repository() {
        let mut targets = Targets::default();
        let local = Machine::Local;
        targets.checkout(&local, "Local", "/code/app", "/code/app", false);
        targets.checkout(&local, "Local", "/wt/app/lucky-harbor", "/code/app", true);
        targets.checkout(&local, "Local", "/wt/app/pr-12/", "/code/app", false);
        targets.checkout(&local, "Local", "/code/butler", "/code/butler", false);
        targets.repo(&local, "Local", "/wt/app/pr-12");
        targets.repo(&local, "Local", "/code/Alpha");
        let (list, focused) = targets.finish();

        let names: Vec<&str> = list.iter().map(RepoTarget::name).collect();
        assert_eq!(names, ["Alpha", "app", "butler"]);
        assert_eq!(focused, Some(1));
        assert!(list[1].holds("/wt/app/pr-12"));
        assert!(!list[2].holds("/wt/app/pr-12"));
        assert!(choices(&list).iter().all(|choice| choice.detail.is_none()));
    }

    #[test]
    fn choices_tell_same_named_repositories_apart() {
        let mut targets = Targets::default();
        targets.repo(&Machine::Local, "Local", "/code/app");
        targets.repo(&Machine::Local, "Local", "/other/app");
        let (list, _) = targets.finish();
        let details: Vec<_> = choices(&list).into_iter().map(|c| c.detail).collect();
        assert_eq!(
            details,
            [Some("/code/app".into()), Some("/other/app".into())]
        );
    }
}
