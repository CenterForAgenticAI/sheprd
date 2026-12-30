//! What the window knows of an alert's target: asking for one, seeing it
//! work and rest, and going back to it. Herdr 1's agents and Herdr 2's are
//! read alike, as the agents panel lists them.

use super::{Alert, Change, FinishAlerts, MAX_FIELD_BYTES, Seen, State, Target, What};
use crate::{
    SheprdWindow,
    agent_favorites::Starred,
    browser::{Location, Scope, Store, scope},
    core_terminals::Host,
    i18n::fl,
    navigation::NavigationTarget,
    sidebar::Listed,
    window::Flash,
};
use gpui::{App, Context, Window};
use sheprd_backend::{AgentStatus, TerminalId};
use std::{cell::Cell, time::Instant};

/// `text` as an alert keeps it, on one line.
fn fit(text: &str) -> String {
    crate::truncate::one_line(
        &crate::notifications::safe_text(text, MAX_FIELD_BYTES / 4),
        MAX_FIELD_BYTES / 8,
    )
}

impl Target {
    pub(crate) fn agent(starred: &Starred) -> Self {
        Self {
            endpoint: starred.endpoint.clone(),
            what: What::Agent(starred.key.clone()),
        }
    }
}

impl SheprdWindow {
    /// Every agent of the host at `index`, whatever the panel's view hides,
    /// from the daemons that answer now.
    fn answering_agents(&self, index: usize) -> Vec<Listed<'_>> {
        let live = self.live_at(index);
        let herdr_1 = live
            .snapshot
            .as_deref()
            .filter(|_| live.status.is_connected())
            .into_iter()
            .flat_map(|snapshot| {
                let agents = snapshot.agents.iter();
                agents.map(move |agent| Listed::Herdr1 { agent, snapshot })
            });
        let core = self
            .listed_core_agents(index)
            .filter(|core| core.answers)
            .into_iter()
            .flat_map(|core| core.agents)
            .map(Listed::Core);
        herdr_1.chain(core).collect()
    }

    /// The agents `target` waits for, of the host at `index`.
    fn alert_agents(&self, index: usize, target: &Target) -> Vec<Listed<'_>> {
        self.answering_agents(index)
            .into_iter()
            .filter(|agent| match &target.what {
                What::Agent(key) => agent.favorite_key().as_ref() == Some(key),
                What::Space(id) => agent.workspace() == id,
            })
            .collect()
    }

    fn endpoint_index(&self, id: &str) -> Option<usize> {
        self.endpoints.iter().position(|endpoint| endpoint.id == id)
    }

    fn agent_busy(&self, index: usize, agent: &Listed<'_>) -> bool {
        matches!(
            self.listed_status(index, agent),
            AgentStatus::Working | AgentStatus::Blocked
        )
    }

    /// The target of the menu's workspace `id` on the selected host, and
    /// whether an alert waits for it. `None` while no agent runs there.
    pub(crate) fn space_alert(&self, id: &str, cx: &App) -> Option<(Target, bool)> {
        let index = self.selected_endpoint;
        let target = Target {
            endpoint: self.endpoints.get(index)?.id.clone(),
            what: What::Space(id.to_owned()),
        };
        let waits = FinishAlerts::waits(cx, &target);
        (waits || !self.alert_agents(index, &target).is_empty()).then_some((target, waits))
    }

    /// Asks for an alert when `target` finishes, or cancels it, and says so.
    /// Returns whether one waits now.
    pub(crate) fn set_finish_alert(
        &mut self,
        target: Target,
        on: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !on {
            FinishAlerts::remove(cx, &target);
            self.show_flash(Flash::hint(fl!("finish-alerts-cancelled")), cx);
            return false;
        }
        let Some((alert, busy)) = self.new_alert(target, cx) else {
            self.show_flash(Flash::warning(fl!("finish-alerts-gone")), cx);
            return false;
        };
        let name = alert.title.clone();
        if !FinishAlerts::arm(cx, alert) {
            self.show_flash(Flash::warning(fl!("finish-alerts-gone")), cx);
            return false;
        }
        let text = if busy {
            fl!("finish-alerts-armed", name = name)
        } else {
            fl!("finish-alerts-armed-idle", name = name)
        };
        self.show_flash(Flash::success(text).with_icon("icons/bell.svg"), cx);
        true
    }

    /// The alert for `target` as it stands, and whether it works now.
    fn new_alert(&self, target: Target, cx: &App) -> Option<(Alert, bool)> {
        let index = self.endpoint_index(&target.endpoint)?;
        let agents = self.alert_agents(index, &target);
        let first = agents.first()?;
        let busy = agents.iter().any(|agent| self.agent_busy(index, agent));
        let workspace = first.workspace().to_owned();
        let place = self.space_name(index, &workspace);
        let mut details = Vec::new();
        let (title, pane) = match &target.what {
            What::Agent(_) => {
                let title = self
                    .listed_pane_name(first, cx)
                    .unwrap_or_else(|| first.name().to_owned());
                if title != first.name() {
                    details.push(first.name().to_owned());
                }
                details.extend(place.clone());
                (title, Some(first.id().to_owned()))
            }
            What::Space(_) => (
                place.clone().unwrap_or_else(|| first.name().to_owned()),
                None,
            ),
        };
        if self.endpoints.len() > 1 {
            details.push(self.endpoints[index].label.clone());
        }
        // An app-kept workspace outlives any Herdr 1 process; a Herdr 2
        // agent's key names its own core.
        let boot = self
            .live_at(index)
            .snapshot
            .as_deref()
            .filter(|snapshot| match &target.what {
                What::Agent(_) => !first.is_core(),
                What::Space(id) => snapshot.workspaces.iter().any(|w| w.workspace_id == *id),
            })
            .map(|snapshot| snapshot.boot_id.clone());
        let alert = Alert {
            boot,
            pane,
            workspace,
            title: fit(&title),
            detail: fit(&details.join(" · ")),
            state: if busy { State::Working } else { State::Armed },
            seen: Cell::new(None),
            target,
        };
        Some((alert, busy))
    }

    /// The workspace `id` as its sidebar row names it.
    fn space_name(&self, index: usize, id: &str) -> Option<String> {
        let herdr_1 = self
            .live_at(index)
            .snapshot
            .as_deref()
            .and_then(|snapshot| {
                let workspace = snapshot.workspaces.iter().find(|w| w.workspace_id == id)?;
                let linked = workspace
                    .worktree
                    .as_ref()
                    .is_some_and(|tree| tree.is_linked_worktree);
                Some(
                    crate::sidebar::label_of(
                        &workspace.label,
                        workspace.branch.as_deref(),
                        workspace.custom_label,
                        linked,
                    )
                    .to_owned(),
                )
            });
        herdr_1.or_else(|| {
            let session = self
                .core_terminals
                .session_of(&scope(self.endpoints.get(index)?))?;
            let workspace = session.workspace(id)?;
            let linked = workspace.worktree.as_ref().is_some_and(|tree| tree.linked);
            Some(
                crate::sidebar::label_of(
                    &workspace.label,
                    workspace.branch.as_deref(),
                    workspace.custom_label,
                    linked,
                )
                .to_owned(),
            )
        })
    }

    /// Whether every daemon that runs a terminal of the app's tabs in the
    /// workspace `id` answers. One that does not lists no agents, so theirs
    /// may still work.
    fn space_answers(&self, scope: &Scope, host: &Host, id: &str, cx: &App) -> bool {
        cx.try_global::<Store>().is_none_or(|store| {
            store
                .in_scope(scope)
                .filter(|tab| tab.workspace_id == id)
                .filter_map(|tab| match &tab.location {
                    Some(Location::CoreTerminal {
                        panes,
                        observe: false,
                        ..
                    }) => Some(panes.terminals()),
                    _ => None,
                })
                .flatten()
                .all(|terminal| self.core_terminals.answers_for(host, terminal))
        })
    }

    /// What this window sees of `alert`'s target; `None` while its host or
    /// daemon does not answer, which says nothing about its agents.
    fn see_target(&self, alert: &Alert, cx: &App) -> Option<Seen> {
        let index = self.endpoint_index(&alert.target.endpoint)?;
        let live = self.live_at(index);
        let scope = scope(&self.endpoints[index]);
        let host = Host::of(&scope);
        let terminal = alert
            .pane
            .as_deref()
            .and_then(|pane| TerminalId::new(pane).ok());
        let snapshot = match &alert.boot {
            Some(boot) => {
                let snapshot = live
                    .snapshot
                    .as_deref()
                    .filter(|_| live.status.is_connected())?;
                if snapshot.boot_id != *boot {
                    return Some(Seen::Gone);
                }
                Some(snapshot)
            }
            None if !self.core_terminals.answers(&host) => return None,
            None => None,
        };
        let agents = self.alert_agents(index, &alert.target);
        if agents.iter().any(|agent| self.agent_busy(index, agent)) {
            return Some(Seen::Busy);
        }
        // Another daemon of the host answering says nothing about this one's.
        let answers = match (&alert.target.what, snapshot) {
            (What::Agent(_), Some(_)) => true,
            (What::Agent(_), None) => terminal
                .as_ref()
                .is_none_or(|terminal| self.core_terminals.answers_for(&host, terminal)),
            (What::Space(id), _) => self.space_answers(&scope, &host, id, cx),
        };
        if !answers {
            return None;
        }
        if !agents.is_empty() {
            return Some(Seen::Resting);
        }
        // No agent left: it finished by exiting if its place is still there.
        let stands = match (&alert.target.what, snapshot) {
            (What::Agent(_), Some(snapshot)) => snapshot
                .panes
                .iter()
                .any(|pane| Some(&pane.pane_id) == alert.pane.as_ref()),
            (What::Agent(_), None) => terminal
                .and_then(|terminal| self.core_terminals.reported(&host, &terminal))
                .is_some_and(|info| info.state == sheprd_backend::RunState::Running),
            (What::Space(id), Some(snapshot)) => {
                snapshot.workspaces.iter().any(|w| w.workspace_id == *id)
            }
            (What::Space(id), None) => self
                .core_terminals
                .session_of(&scope)
                .is_some_and(|session| session.workspace(id).is_some()),
        };
        Some(if stands { Seen::Resting } else { Seen::Gone })
    }

    /// Follows the alerts' targets, and whether there is a card to show.
    pub(crate) fn poll_finish_alerts(&mut self, cx: &mut Context<Self>) {
        self.see_finish_alerts(Instant::now(), cx);
        self.menu.finish_alerts = FinishAlerts::finished(cx).next().is_some();
    }

    pub(crate) fn see_finish_alerts(&self, now: Instant, cx: &mut Context<Self>) {
        let changes: Vec<(Target, Change)> = FinishAlerts::all(cx)
            .iter()
            .filter(|alert| alert.state != State::Finished)
            .filter_map(|alert| {
                let change = alert.note(self.see_target(alert, cx)?, now)?;
                Some((alert.target.clone(), change))
            })
            .collect();
        if !changes.is_empty() {
            FinishAlerts::apply(cx, &changes);
        }
    }

    /// Goes to what a finished alert is about and dismisses it: its agent,
    /// else the workspace it ran in.
    pub(super) fn open_finish_alert(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace) = FinishAlerts::all(cx)
            .iter()
            .find(|alert| alert.target == *target)
            .map(|alert| alert.workspace.clone())
        else {
            return;
        };
        let agent = self.endpoint_index(&target.endpoint).and_then(|index| {
            let agents = self.alert_agents(index, target);
            // Of several, none is the one to open.
            (agents.len() == 1).then(|| agents[0].target())
        });
        let endpoint = target.endpoint.as_str();
        if let Some(agent) = agent {
            self.open_listed_agent(endpoint, &agent, window, cx);
        } else if !self.navigate_endpoint(endpoint, NavigationTarget::Workspace(&workspace), cx) {
            self.show_flash(Flash::warning(fl!("finish-alerts-gone")), cx);
            return;
        }
        FinishAlerts::remove(cx, target);
    }
}
