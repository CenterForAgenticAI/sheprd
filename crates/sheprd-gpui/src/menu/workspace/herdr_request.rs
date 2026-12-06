//! A new Herdr 1 worktree asked for from the command line
//! (`sheprd worktree create --yes --backend herdr`): Herdr 1's daemon makes
//! it at once, without the dialog, as a background creation
//! (`creations.rs`) that leaves the person's workspace in front.

use super::{
    WorkspaceTarget,
    kept_request::{Answer, Asked},
};
use crate::SheprdWindow;

/// The `worktree.create` parameters that branch `target`, as the dialog
/// sends them, but in the background: `branch` from `base`, a local branch
/// or `HEAD`, else from where the dialog would start. A linked checkout
/// asks its repository's main checkout, the only source Herdr accepts, from
/// its own branch when the base is its `HEAD`; a detached one is refused.
fn params(
    target: &WorkspaceTarget,
    cwd: &str,
    branch: &str,
    base: Option<&str>,
) -> crate::Result<serde_json::Value> {
    let super::kept_worktrees::Ask::Create { base, .. } =
        super::kept_request::cli_ask(target, branch.to_owned(), base)?
    else {
        return Err(crate::Error::StaleWorkspace);
    };
    let linked = target
        .worktree
        .as_ref()
        .filter(|tree| tree.is_linked_worktree);
    let (cwd, base) = match linked {
        Some(tree) => {
            let root = crate::worktree::checkout_root(&tree.key)
                .ok_or(crate::Error::WorkspaceRepositoryChanged)?
                .to_owned();
            // Herdr reads `HEAD` in the main checkout it is asked from, so
            // a linked checkout's own `HEAD` is named by its branch.
            let base = if base == "HEAD" {
                let branch = target
                    .branch
                    .as_deref()
                    .ok_or(crate::Error::InvalidBranchName)?;
                crate::worktree::validate_branch(branch)?;
                format!("refs/heads/{branch}")
            } else {
                base
            };
            (root, base)
        }
        None => (cwd.to_owned(), base),
    };
    Ok(serde_json::json!({
        "cwd": cwd,
        "base": base,
        "branch": branch,
        "focus": false,
        "trust_repository": false,
    }))
}

impl SheprdWindow {
    /// Asks Herdr 1's daemon on the shown host for a new worktree of the
    /// workspace `id`, kept by either backend, with `branch` (else a
    /// generated one) from `base`, in the background: its row shows in the
    /// sidebar as the dialog's does, and `answer` is told how it ended. A
    /// refusal before the request is sent is returned.
    pub(crate) fn create_herdr_worktree_now(
        &mut self,
        id: &str,
        branch: Option<String>,
        base: Option<&str>,
        answer: Answer,
    ) -> crate::Result<()> {
        if !self.live.status.is_connected() {
            return Err(crate::Error::NotConnected);
        }
        if !self.selected_is_remote() && !self.live.local_daemon_peer {
            return Err(sheprd_github::pull_request::Error::UntrustedEndpoint.into());
        }
        let boot = self
            .live
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.boot_id.clone())
            .ok_or(crate::Error::NoSnapshot)?;
        let workspace = self
            .sessions(self.selected_endpoint)
            .workspace(id)
            .cloned()
            .ok_or(crate::Error::StaleWorkspace)?;
        let mut target = WorkspaceTarget::kept(&workspace);
        target.boot_id.clone_from(&boot);
        target.keeper = sheprd_session::Keeper::Herdr1;
        let branch = branch.unwrap_or_else(crate::worktree::proposed_branch);
        let params = params(&target, &workspace.cwd, &branch, base)?;
        self.create_for_command(target, &boot, params, Asked::for_branch(answer, branch))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
