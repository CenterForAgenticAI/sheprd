//! App-wide background automatic Git pull across open local repositories.
//!
//! One [`sheprd_vcs::git::AutoPull`] worker serves every window so multiple
//! windows never fetch or fast-forward the same repository concurrently. Like
//! [`crate::network_quality`], the worker stops after [`RELEASE`] once no
//! window has `auto_pull` enabled.
// i18n: migrated

use crate::{
    SheprdWindow,
    git::{AutoPull, AutoPullCheckout, Pulled},
    i18n::fl,
    pull_request::{Input, Origin, kept_input, workspace_input},
    window::Flash,
};
use gpui::{App, Context, Global};
use sheprd_client::protocol::AgentStatus;
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// How long the shared worker outlives the last window that had `auto_pull` on,
/// so staggered config reloads across windows never interrupt an active pass.
const RELEASE: Duration = Duration::from_secs(1);

#[derive(Default)]
struct AutoPullService {
    worker: AutoPull,
    wanted: Option<Instant>,
}

impl Global for AutoPullService {}

impl AutoPullService {
    fn poll(
        &mut self,
        enabled: bool,
        checkouts: Vec<AutoPullCheckout>,
        now: Instant,
    ) -> Vec<Pulled> {
        if enabled {
            self.wanted = Some(now);
        }
        let wanted = self
            .wanted
            .is_some_and(|at| now.saturating_duration_since(at) < RELEASE);
        if !wanted {
            if self.wanted.is_some() {
                self.worker.reset();
                self.wanted = None;
            }
            return Vec::new();
        }
        if enabled {
            self.worker.sync(checkouts, now);
        }
        self.worker.poll(now)
    }
}

/// Format the success flash after one or more branches were fast-forwarded.
fn pulled_notice(pulled: &[Pulled]) -> Option<String> {
    let mut branches: Vec<&str> = Vec::new();
    for repo in pulled {
        for branch in &repo.branches {
            branches.push(branch.as_str());
        }
    }
    match branches.as_slice() {
        [] => None,
        [branch] => Some(fl!("window-notices-auto-pulled-branch", branch = *branch)),
        many => Some(fl!(
            "window-notices-auto-pulled-branches",
            count = many.len() as u64
        )),
    }
}

impl SheprdWindow {
    /// Synchronize open local repositories with the app-wide auto-pull worker
    /// when `auto_pull` is enabled, refreshing Git status and flashing a brief
    /// notice whenever branches advance.
    pub(crate) fn update_auto_pull(&mut self, cx: &mut Context<Self>) {
        let enabled = self.config.auto_pull;
        let checkouts = if enabled {
            self.auto_pull_checkouts()
        } else {
            Vec::new()
        };
        let pulled = poll_service(enabled, checkouts, Instant::now(), cx);
        if pulled.is_empty() {
            return;
        }
        self.git.expire_all(Instant::now());
        if let Some(message) = pulled_notice(&pulled) {
            self.show_flash(Flash::success(message), cx);
        }
        cx.notify();
    }

    /// Every local checkout open in this window (Herdr 1 workspaces, Herdr 2
    /// kept workspaces, and the focused local checkout), along with whether an
    /// agent or manual Git action is currently busy in each one.
    fn auto_pull_checkouts(&self) -> Vec<AutoPullCheckout> {
        let mut checkouts = Vec::new();
        let manual_busy = self.git.running().is_some();
        let tracked = self.git.tracked();

        if !self.endpoints.is_empty()
            && self.local_git_endpoint(0)
            && let Some(snapshot) = self.live_at(0).snapshot.as_ref()
        {
            let core_agents = self.sessions(0).core;
            for workspace in &snapshot.workspaces {
                let input = workspace_input(workspace, &Origin::Local).ok().or_else(|| {
                    // Detached HEAD workspaces still identify a repository
                    // whose other branches should be pulled.
                    let repo_key = workspace
                        .worktree
                        .as_ref()
                        .map(|tree| tree.key.clone())
                        .filter(|key| Path::new(key).is_absolute());
                    let checkout = (!workspace.new_workspace_cwd.is_empty()
                        && Path::new(&workspace.new_workspace_cwd).is_absolute())
                    .then(|| workspace.new_workspace_cwd.clone());
                    if repo_key.is_none() && checkout.is_none() {
                        return None;
                    }
                    Some(Input {
                        repo_key,
                        branch: String::new(),
                        checkout,
                    })
                });
                let Some(input) = input else {
                    continue;
                };
                let core_busy = core_agents.as_ref().is_some_and(|core| {
                    core.agents.iter().any(|agent| {
                        agent.workspace == workspace.workspace_id
                            && matches!(agent.status, AgentStatus::Working | AgentStatus::Blocked)
                    })
                });
                let busy = matches!(
                    workspace.agent_status,
                    AgentStatus::Working | AgentStatus::Blocked
                ) || core_busy
                    || (manual_busy && tracked == Some(&input));
                checkouts.push(AutoPullCheckout { input, busy });
            }
        }

        if let Some(index) = self.core_host()
            && let Some(core) = self.sessions(index).core
        {
            for workspace in &core.workspaces {
                let input = kept_input(workspace, false).or_else(|| {
                    let repo_key = workspace
                        .worktree
                        .as_ref()
                        .map(|tree| tree.key.clone())
                        .filter(|key| Path::new(key).is_absolute());
                    let checkout = (!workspace.cwd.is_empty()
                        && Path::new(&workspace.cwd).is_absolute())
                    .then(|| workspace.cwd.clone());
                    if repo_key.is_none() && checkout.is_none() {
                        return None;
                    }
                    Some(Input {
                        repo_key,
                        branch: String::new(),
                        checkout,
                    })
                });
                let Some(input) = input else {
                    continue;
                };
                let busy = matches!(
                    workspace.status,
                    AgentStatus::Working | AgentStatus::Blocked
                ) || (manual_busy && tracked == Some(&input));
                checkouts.push(AutoPullCheckout { input, busy });
            }
        }

        if let Some(input) = self.git_input() {
            let busy = manual_busy && tracked == Some(&input);
            checkouts.push(AutoPullCheckout { input, busy });
        }

        checkouts
    }
}

fn poll_service(
    enabled: bool,
    checkouts: Vec<AutoPullCheckout>,
    now: Instant,
    cx: &mut App,
) -> Vec<Pulled> {
    let service = cx.default_global::<AutoPullService>();
    service.poll(enabled, checkouts, now)
}

#[cfg(test)]
mod tests;
