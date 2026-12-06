//! A new Herdr 1 worktree asked for from the command line
//! (`sheprd worktree create --yes --backend herdr`): Herdr 1's daemon makes
//! it at once, without the dialog, as the dialog's Create button asks it,
//! but in the background, leaving the person's workspace in front. The
//! request waits in its own answer slot, so an open dialog never takes it.

use super::{
    WorkspaceTarget,
    kept_request::{Answer, Created, NotMade},
};
use crate::{SheprdWindow, i18n::fl, state::Answer as Slot};
use gpui::Context;

/// A command-line Herdr 1 creation the daemon has not answered yet.
pub(crate) struct Pending {
    request: String,
    answer: Answer,
    branch: String,
    /// The host and connection it was sent on, by selection epoch and
    /// endpoint generation: a newer one never hears its answer.
    endpoint: (u64, u64),
    endpoint_id: String,
    /// The workspace it branched, for the new checkout's setup script.
    target: WorkspaceTarget,
}

/// The `worktree.create` parameters that branch `target`, as the dialog
/// sends them, but in the background: `branch` from `base`, a local branch
/// or `HEAD`, else from where the dialog would start. A linked checkout
/// asks its repository's main checkout, the only source Herdr accepts.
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
    let cwd = match target
        .worktree
        .as_ref()
        .filter(|tree| tree.is_linked_worktree)
    {
        Some(tree) => crate::worktree::checkout_root(&tree.key)
            .ok_or(crate::Error::WorkspaceRepositoryChanged)?
            .to_owned(),
        None => cwd.to_owned(),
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
    /// generated one) from `base`. `answer` is told how it ended once the
    /// daemon answers. A refusal before the request is sent is returned.
    pub(crate) fn create_herdr_worktree_now(
        &mut self,
        id: &str,
        branch: Option<String>,
        base: Option<&str>,
        answer: Answer,
    ) -> crate::Result<()> {
        if self.cli_creation.is_some() {
            return Err(crate::Error::ConnectionBusy);
        }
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
        target.boot_id = boot.clone();
        target.keeper = sheprd_session::Keeper::Herdr1;
        let branch = branch.unwrap_or_else(crate::worktree::proposed_branch);
        let params = params(&target, &workspace.cwd, &branch, base)?;
        let endpoint = &self.endpoints[self.selected_endpoint];
        let request = endpoint.connection.request_creation_now(&boot, params)?;
        self.cli_creation = Some(Pending {
            request,
            answer,
            branch,
            endpoint: (self.selection_epoch, endpoint.generation),
            endpoint_id: endpoint.id.clone(),
            target,
        });
        Ok(())
    }

    /// Tells a command-line Herdr 1 creation how it ended once the daemon
    /// answers, and starts the new checkout's setup script; one whose host
    /// or daemon changed meanwhile is told it was not made.
    pub(in crate::menu) fn poll_cli_creation(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = &self.cli_creation else {
            return;
        };
        let endpoint = &self.endpoints[self.selected_endpoint];
        let boot = self
            .live
            .snapshot
            .as_ref()
            .filter(|_| self.live.status.is_connected())
            .map(|snapshot| snapshot.boot_id.as_str());
        let current = pending.endpoint == (self.selection_epoch, endpoint.generation)
            && boot == Some(pending.target.boot_id.as_str());
        if !current {
            if let Some(pending) = self.cli_creation.take() {
                pending.answer.tell(Err(NotMade::Refused(
                    crate::Error::StaleConnection.to_string(),
                )));
            }
            return;
        }
        let request = pending.request.clone();
        let Some(result) = self.take_answer(Slot::Creation, &request) else {
            return;
        };
        let Some(pending) = self.cli_creation.take() else {
            return;
        };
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                return pending
                    .answer
                    .tell(Err(NotMade::Refused(error.to_string())));
            }
        };
        if let Some(error) = response.get("error").filter(|error| !error.is_null()) {
            let (code, message) = crate::menu::endpoint_error(error);
            return pending
                .answer
                .tell(Err(NotMade::Refused(format!("{code}: {message}"))));
        }
        let result = &response["result"];
        let text = |value: &serde_json::Value| {
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let made = (result["type"] == "worktree_created")
            .then(|| text(&result["workspace"]["workspace_id"]))
            .flatten();
        let Some(workspace) = made else {
            return pending
                .answer
                .tell(Err(NotMade::Refused(fl!("workspace-dialog-unexpected"))));
        };
        let path = text(&result["workspace"]["worktree"]["checkout_path"]).unwrap_or_default();
        let setup = self
            .setup_launch_for(&pending.target, pending.endpoint, result, &workspace)
            .map(|launch| crate::worktree_scripts::Launch {
                focus: false,
                ..launch
            });
        pending.answer.tell(Ok(Created {
            host: pending.endpoint_id,
            workspace,
            path,
            branch: pending.branch,
        }));
        if let Some(launch) = setup
            && let Err(error) = self.start_worktree_script(launch, cx)
        {
            self.local_error = Some(fl!(
                "workspace-dialog-setup-failed",
                error = error.to_string()
            ));
            cx.notify();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
