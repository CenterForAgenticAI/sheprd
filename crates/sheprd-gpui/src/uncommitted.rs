//! Whether a workspace's checkout has uncommitted changes, untracked files
//! included, from one place for every surface: this computer's Git for its
//! own checkouts, and an SSH device's report for that device's. The
//! sidebar's pencil and the chat's right pane read it, so they never
//! disagree about whether a commit is waiting.

use crate::{
    SheprdWindow,
    pull_request::{Origin, session_workspace_input},
    remote::host_pull_requests::HostPullRequests,
};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::pull_requests::PullRequests;
use sheprd_session::Workspace;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

/// Where a device's uncommitted answers come from.
pub(crate) enum Source<'a> {
    /// This computer probes its own checkouts.
    Local(&'a crate::git::Git),
    /// An SSH device reports its own; `None` while no fresh report is shown.
    Reported(Option<std::sync::Arc<PullRequests>>),
}

impl Source<'_> {
    /// SSH hosts also know which branches have commits beyond the default
    /// branch and a completed lookup that found no PR. A missing number
    /// alone is not evidence of either.
    pub(crate) fn reported_unopened(&self, workspace: &Workspace) -> bool {
        let Self::Reported(Some(report)) = self else {
            return false;
        };
        report.unopened.iter().any(|mark| {
            mark.cwd == workspace.cwd && workspace.branch.as_deref() == Some(mark.branch.as_str())
        })
    }

    /// Whether `workspace`'s checkout has uncommitted changes, `None` when
    /// nothing says yet, so no surface calls an unprobed tree clean.
    pub(crate) fn of(&self, workspace: &Workspace) -> Option<bool> {
        match self {
            Self::Local(git) => local(git, workspace),
            Self::Reported(report) => reported(report.as_deref()?, workspace),
        }
    }
}

/// The focused checkout's live answer when `workspace` is it, else its
/// last probe. Each session has its own focused row, so focus alone never
/// lends one checkout's answer to another.
fn local(git: &crate::git::Git, workspace: &Workspace) -> Option<bool> {
    let input = session_workspace_input(workspace, &Origin::Local);
    let focused = git.tracked().is_some_and(|tracked| {
        input.as_ref() == Some(tracked)
            || (!workspace.cwd.is_empty()
                && tracked.checkout.as_deref() == Some(workspace.cwd.as_str()))
    });
    focused
        .then(|| git.uncommitted())
        .flatten()
        .or_else(|| input.as_ref().and_then(|input| git.dirty_for_input(input)))
}

/// What the device's report says, matched by folder and branch as its pull
/// requests are. The report lists every uncommitted checkout it probed, so
/// one it leaves out is clean.
fn reported(report: &PullRequests, workspace: &Workspace) -> Option<bool> {
    let branch = workspace.branch.as_deref()?;
    Some(
        report
            .uncommitted
            .iter()
            .any(|mark| mark.cwd == workspace.cwd && mark.branch == branch),
    )
}

impl SheprdWindow {
    /// Where the device at `index` gets its uncommitted answers, if any.
    pub(crate) fn uncommitted_source(&self, index: usize, cx: &gpui::App) -> Option<Source<'_>> {
        let endpoint = self.endpoints.get(index)?;
        // Only this computer's checkouts are probed here.
        if !endpoint.connection.target.is_remote() {
            return (index == 0).then_some(Source::Local(&self.git));
        }
        if !matches!(endpoint.connection.target, ConnectTarget::Ssh { .. }) {
            return None;
        }
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &endpoint.live
        };
        // Workspace folders mean something only in the session they came from.
        let boot = live
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.boot_id.as_str());
        let report = HostPullRequests::report(cx, &endpoint.id)
            .filter(|report| boot.is_none_or(|boot| boot == report.shown.boot_id))
            .map(|report| report.shown);
        Some(Source::Reported(report))
    }
}
