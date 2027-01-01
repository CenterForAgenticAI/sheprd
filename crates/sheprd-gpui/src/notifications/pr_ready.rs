//! Pull-request "Ready to merge" notifications across local and remote hosts.
//!
//! Reads the pull requests desktop already caches (`self.menu.pr_cache` +
//! `HostPullRequests`), feeds each host's snapshot into the shared `ReadyPulls`
//! tracker (`sheprd-remote-control::push::ReadyPulls`) with a silent first-seen
//! baseline, and emits a `DesktopAlertKind::PrReady` once per newly-ready head.
// i18n: migrated

use crate::{
    SheprdWindow,
    i18n::fl,
    notifications::{
        desktop::{DesktopAlert, DesktopAlertKind, DesktopAlertTarget, DesktopAlerts},
        safe_text,
    },
    pull_request::session_workspace_input,
};
use gpui::{Context, Window};
use sheprd_remote_control::control::pull_requests::{PullRequests, WorkspacePullRequest};
use std::time::{Duration, Instant, SystemTime};

/// How often to scan the in-memory PR store for newly-ready transitions.
const CHECK_INTERVAL: Duration = Duration::from_secs(2);

impl SheprdWindow {
    /// Scans cached PRs for every enabled endpoint (local + remote SSH) and
    /// emits `Ready to merge` alerts whenever an open PR transitions to
    /// `Tone::Ready` on a new head commit.
    pub(crate) fn poll_pr_ready_notifications(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        {
            let store = cx.default_global::<DesktopAlerts>();
            if store
                .pr_checked
                .is_some_and(|at| now.saturating_duration_since(at) < CHECK_INTERVAL)
            {
                return;
            }
            store.pr_checked = Some(now);
        }
        let multi = self.endpoints.len() > 1;
        let mut pending: Vec<DesktopAlert> = Vec::new();
        for index in 0..self.endpoints.len() {
            let endpoint = &self.endpoints[index];
            if !endpoint.enabled {
                continue;
            }
            let endpoint_id = endpoint.id.clone();
            let host_label = (multi || endpoint.connection.target.is_remote())
                .then(|| safe_text(&endpoint.label, 48));
            let Some(view) = self
                .reported_pr_view(index)
                .or_else(|| self.own_pr_view(index))
            else {
                continue;
            };
            let boot_id = {
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &endpoint.live
                };
                live.snapshot
                    .as_ref()
                    .map(|s| s.boot_id.clone())
                    .unwrap_or_else(|| format!("host:{endpoint_id}"))
            };
            let sessions = self.sessions(index);
            let merged = sessions.merged();
            let mut entries: Vec<WorkspacePullRequest> = Vec::new();
            let mut url_to_workspace: std::collections::HashMap<String, String> =
                std::collections::HashMap::new();
            for workspace in &merged.workspaces {
                let Some(input) = session_workspace_input(workspace, &view.origin) else {
                    continue;
                };
                let Some(pr) = self.menu.pr_cache.peek_input(&view, &input) else {
                    continue;
                };
                let head_oid =
                    sheprd_remote_control::control::pull_requests::reported_oid(&pr.head_ref_oid);
                url_to_workspace
                    .entry(pr.url.clone())
                    .or_insert_with(|| workspace.id.clone());
                entries.push(WorkspacePullRequest {
                    workspace_id: workspace.id.clone(),
                    cwd: workspace.cwd.clone(),
                    branch: input.branch.clone(),
                    number: pr.number,
                    url: pr.url.clone(),
                    tone: pr.tone(),
                    title: pr.title.clone(),
                    state: pr.state,
                    details: None,
                    facts: None,
                    head_oid,
                });
            }
            if entries.is_empty() {
                continue;
            }
            let snapshot = PullRequests {
                boot_id,
                entries,
                ..Default::default()
            };
            let alerts = cx
                .default_global::<DesktopAlerts>()
                .ready_pulls
                .entry(endpoint_id.clone())
                .or_default()
                .update(&snapshot, sheprd_remote_control::push::Privacy::Excerpt);
            for note in alerts {
                let Some(url) = note.pr.clone() else {
                    continue;
                };
                let workspace_id = url_to_workspace.get(&url).cloned();
                let id = cx.default_global::<DesktopAlerts>().alloc_id();
                pending.push(DesktopAlert {
                    id,
                    tag: format!("pr:{url}"),
                    kind: DesktopAlertKind::PrReady,
                    host_label: host_label.clone(),
                    category_pill: (!note.subtitle.is_empty())
                        .then(|| safe_text(&note.subtitle, 64))
                        .or_else(|| Some(fl!("notifications-category-pr-ready"))),
                    agent: None,
                    title: fl!("notifications-category-pr-ready"),
                    digest_line: (!note.subtitle.is_empty()).then(|| safe_text(&note.subtitle, 80)),
                    body: (!note.body.is_empty()).then(|| safe_text(&note.body, 200)),
                    wizz: false,
                    target: DesktopAlertTarget::PullRequest {
                        url: url.clone(),
                        endpoint_id: Some(endpoint_id.clone()),
                        workspace_id,
                    },
                    request: None,
                    permission_key: None,
                    pr_url: Some(url),
                    next_step: None,
                    at: SystemTime::now(),
                    expires_at: now + DesktopAlertKind::PrReady.lifetime(),
                    paused_remaining: None,
                });
            }
        }
        for alert in pending {
            self.dispatch_desktop_alert(alert, window, cx);
        }
    }
}
