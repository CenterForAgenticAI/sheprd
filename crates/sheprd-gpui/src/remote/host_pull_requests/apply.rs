//! A window's side of host reports: each SSH device with a fresh report
//! shows its checkouts' pull requests from it, under a view of their own,
//! and its own lookups stop until the report goes stale.

use super::HostPullRequests;
use crate::{
    SheprdWindow,
    pull_request::{Input, Origin, PullRequest, Reported, View, session_workspace_input},
};
use gpui::Context;
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::pull_requests::{PullRequests, WorkspacePullRequest};
use std::time::Instant;

/// The account key of a reported view. GitHub logins never start with
/// `@`, so it names no account set.
pub(crate) const HOST_LOGIN: &str = "@host";

/// What a device's report says of each of its checkouts, as last copied
/// into the store.
pub(crate) type Answers = Vec<(Input, Option<WorkspacePullRequest>)>;

impl SheprdWindow {
    /// The view of a device whose own daemon reports its pull requests,
    /// while its report is shown.
    pub(crate) fn reported_pr_view(&self, index: usize) -> Option<View> {
        let endpoint = self.endpoints.get(index)?;
        endpoint.reported_prs.as_ref()?;
        let ConnectTarget::Ssh { target, .. } = &endpoint.connection.target else {
            return None;
        };
        Some(reported_view(target))
    }

    /// Copies each SSH device's fresh report into the store, and forgets
    /// a stale one. Whether anything shown changed.
    pub(crate) fn apply_reported_pull_requests(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let mut changed = false;
        for index in 0..self.endpoints.len() {
            let endpoint = &self.endpoints[index];
            let ConnectTarget::Ssh { target, .. } = &endpoint.connection.target else {
                continue;
            };
            let view = reported_view(target);
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            // Workspace IDs mean something only in the session they came
            // from: a report of another boot of the host's Herdr waits.
            let boot = live
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.boot_id.as_str());
            let report = HostPullRequests::report(cx, &endpoint.id)
                .filter(|report| boot.is_none_or(|boot| boot == report.shown.boot_id));
            let Some(report) = report else {
                if self.endpoints[index].reported_prs.take().is_some() {
                    self.menu.pr_cache.report(&view, Vec::new(), now);
                    changed = true;
                }
                continue;
            };
            let answers = self.reported_answers(index, &view.origin, &report.shown);
            if self.endpoints[index].reported_prs.as_ref() == Some(&answers) {
                continue;
            }
            let values = answers
                .iter()
                .map(|(input, entry)| (input.clone(), entry.as_ref().map(reported_pull_request)))
                .collect();
            self.menu.pr_cache.report(&view, values, now);
            self.endpoints[index].reported_prs = Some(answers);
            changed = true;
        }
        if changed {
            self.sync_pr_scope();
        }
        changed
    }

    /// Each of the device's checkouts, keyed as its rows read them, with
    /// the badge its report gives the workspace, matched by ID and checked
    /// against its folder and branch.
    fn reported_answers(&self, index: usize, origin: &Origin, shown: &PullRequests) -> Answers {
        let sessions = self.sessions(index);
        let merged = sessions.merged();
        let mut answers: Answers = Vec::new();
        for workspace in &merged.workspaces {
            let Some(input) = session_workspace_input(workspace, origin) else {
                continue;
            };
            if answers.iter().any(|(known, _)| *known == input) {
                continue;
            }
            let branch = workspace.branch.as_deref().unwrap_or_default();
            let place = |entry: &&WorkspacePullRequest| {
                entry.branch == branch && entry.cwd == workspace.cwd
            };
            let entry = shown
                .entries
                .iter()
                .find(|entry| entry.workspace_id == workspace.id && place(entry))
                .or_else(|| shown.entries.iter().find(place))
                .cloned();
            answers.push((input, entry));
        }
        answers
    }
}

fn reported_view(target: &str) -> View {
    View {
        origin: Origin::Ssh(target.to_owned()),
        login: HOST_LOGIN.to_owned(),
    }
}

fn reported_pull_request(entry: &WorkspacePullRequest) -> PullRequest {
    PullRequest::reported(&Reported {
        number: entry.number,
        url: &entry.url,
        title: &entry.title,
        state: entry.state,
        tone: entry.tone,
        branch: &entry.branch,
    })
}
