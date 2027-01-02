//! What the window knows of an alert's target: asking for one, seeing it
//! work and rest, and going back to it. Herdr 1's agents and Herdr 2's are
//! read alike, as the agents panel lists them.

use super::{
    Alert, Change, FinishAlerts, MAX_FIELD_BYTES, State,
    device::{Device, Holds},
    target::{Place, Target, What},
};
use crate::{
    SheprdWindow,
    browser::{TabId, scope},
    core_terminals::{Host, t3},
    i18n::fl,
    navigation::NavigationTarget,
    notification_mutes::Daemon,
    sidebar::{AgentTarget, Listed},
    window::Flash,
};
use gpui::{App, Context, Window};
use sheprd_backend::TerminalId;
use std::{
    cell::Cell,
    collections::HashMap,
    time::{Duration, Instant},
};

/// How often a window looks at the alerts' targets: well within `MAX_GAP`,
/// and far less often than it draws.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// What came of asking for an alert or cancelling it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Waits,
    Cancelled,
    /// No agent runs there that this window can watch.
    NotRunning,
    /// As many alerts wait as are kept.
    Full,
}

/// Where Open goes for a finished alert.
enum Way {
    Agent(AgentTarget),
    Workspace,
    /// Its device or session is not connected here.
    Away,
    Gone,
}

/// `text` as an alert keeps it, on one line.
fn fit(text: &str) -> String {
    crate::truncate::one_line(
        &crate::notifications::safe_text(text, MAX_FIELD_BYTES / 4),
        MAX_FIELD_BYTES / 8,
    )
}

impl SheprdWindow {
    fn endpoint_index(&self, id: &str) -> Option<usize> {
        self.endpoints.iter().position(|endpoint| endpoint.id == id)
    }

    /// The Herdr 1 daemon of the host at `index`, as last heard from.
    pub(super) fn herdr_1_place(&self, index: usize) -> Option<Place> {
        Some(Place::Herdr1 {
            daemon: Daemon::of(self.endpoints.get(index)?),
            boot: self.live_at(index).snapshot.as_ref()?.boot_id.clone(),
        })
    }

    /// Where the Herdr 2 terminal `id` of the host at `index` runs. `None`
    /// while its core, which alone tells its ID from another's, is unknown.
    fn terminal_place(&self, index: usize, id: &str) -> Option<Place> {
        let endpoint = self.endpoints.get(index)?;
        let scope = scope(endpoint);
        let unique =
            TerminalId::new(id).is_ok_and(|id| id.is_tmux() || id.is_sheprd() || id.is_rex());
        let endpoint = endpoint.id.clone();
        if unique {
            return Some(Place::App { endpoint, scope });
        }
        let core = self.core_terminals.core_id(&Host::of(&scope))?.to_owned();
        Some(Place::Core {
            endpoint,
            scope,
            core,
        })
    }

    /// `agent`, of the host at `index`, as an alert names it.
    pub(super) fn agent_target(&self, index: usize, agent: &Listed<'_>) -> Option<Target> {
        let place = match agent {
            Listed::Herdr1 { .. } => self.herdr_1_place(index),
            Listed::Core(_) => self.terminal_place(index, agent.id()),
        }?;
        Some(Target {
            place,
            what: What::Agent(agent.id().to_owned()),
        })
    }

    /// The workspace `id` of the host at `index`, as an alert names it.
    pub(super) fn space_target(&self, index: usize, id: &str) -> Option<Target> {
        let herdr_1 = self
            .live_at(index)
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.workspaces.iter().any(|w| w.workspace_id == id));
        let place = if herdr_1 {
            self.herdr_1_place(index)?
        } else {
            let endpoint = self.endpoints.get(index)?;
            Place::App {
                endpoint: endpoint.id.clone(),
                scope: scope(endpoint),
            }
        };
        Some(Target {
            place,
            what: What::Space(id.to_owned()),
        })
    }

    /// The agent in `terminal` of `tab` as an alert names it, if one runs
    /// there.
    pub(crate) fn terminal_target(&self, tab: TabId, terminal: &TerminalId) -> Option<Target> {
        let host = self.core_terminals.host_of(tab);
        let index = self
            .endpoints
            .iter()
            .position(|endpoint| Host::of(&scope(endpoint)) == host)?;
        let session = self
            .core_terminals
            .session_of(&scope(&self.endpoints[index]))?;
        session
            .agents
            .iter()
            .any(|agent| agent.pane == terminal.as_str())
            .then(|| self.terminal_place(index, terminal.as_str()))
            .flatten()
            .map(|place| Target {
                place,
                what: What::Agent(terminal.as_str().to_owned()),
            })
    }

    /// The agent in the Herdr 1 `pane` of the selected host as an alert names
    /// it, if one runs there.
    pub(crate) fn pane_target(&self, pane: &str) -> Option<Target> {
        let snapshot = self.live.snapshot.as_ref()?;
        snapshot.agents.iter().find(|agent| agent.pane_id == pane)?;
        self.named_target(self.selected_endpoint, pane)
    }

    /// `pane`, as `chat` keys panes, as an alert names an agent there, whether
    /// or not one runs: a Herdr 1 pane of the host at `index`, or a
    /// herdr-core terminal of the host its key names.
    pub(crate) fn named_target(&self, index: usize, pane: &str) -> Option<Target> {
        let (place, id) = match crate::chat::core_pane::parse_key(pane) {
            Some((host, terminal)) => {
                let index = self
                    .endpoints
                    .iter()
                    .position(|endpoint| Host::of(&scope(endpoint)) == host)?;
                let id = terminal.as_str().to_owned();
                (self.terminal_place(index, &id)?, id)
            }
            None => (self.herdr_1_place(index)?, pane.to_owned()),
        };
        Some(Target {
            place,
            what: What::Agent(id),
        })
    }

    /// Whether an agent runs in `target` that this window can watch.
    pub(crate) fn runs_agent(&self, target: &Target, cx: &App) -> bool {
        self.endpoint_index(target.place.endpoint())
            .and_then(|index| Device::read(self, index, cx))
            .is_some_and(|device| {
                device.holds(&target.place) == Holds::Here && !device.agents_of(target).is_empty()
            })
    }

    /// The target of the menu's workspace `id` on the selected host, and
    /// whether an alert waits for it. `None` while no agent runs there.
    pub(crate) fn space_alert(&self, id: &str, cx: &App) -> Option<(Target, bool)> {
        let index = self.selected_endpoint;
        let target = self.space_target(index, id)?;
        let waits = FinishAlerts::waits(cx, &target);
        (waits || self.runs_agent(&target, cx)).then_some((target, waits))
    }

    /// Asks for an alert when `target` finishes, or cancels it, and says so.
    pub(crate) fn set_finish_alert(
        &mut self,
        target: Target,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Asked {
        let (asked, flash) = if on {
            self.ask_finish_alert(target, cx)
        } else {
            FinishAlerts::remove(cx, &target);
            let flash = Flash::hint(fl!("finish-alerts-cancelled"));
            (Asked::Cancelled, flash)
        };
        self.show_flash(flash, cx);
        asked
    }

    fn ask_finish_alert(&self, target: Target, cx: &mut Context<Self>) -> (Asked, Flash) {
        let Some(alert) = self.new_alert(target, cx) else {
            let flash = Flash::warning(fl!("finish-alerts-gone"));
            return (Asked::NotRunning, flash);
        };
        let (name, state) = (alert.title.clone(), alert.state);
        let asked = FinishAlerts::arm(cx, alert);
        let flash = match (asked, state) {
            (Asked::Full, _) => Flash::warning(fl!("finish-alerts-full")),
            (Asked::NotRunning | Asked::Cancelled, _) => Flash::warning(fl!("finish-alerts-gone")),
            (Asked::Waits, State::Armed) => {
                Flash::success(fl!("finish-alerts-armed-idle", name = name))
                    .with_icon("icons/bell.svg")
            }
            (Asked::Waits, State::Working | State::Finished) => {
                Flash::success(fl!("finish-alerts-armed", name = name)).with_icon("icons/bell.svg")
            }
        };
        (asked, flash)
    }

    /// The alert for `target` as it stands, while an agent runs there.
    fn new_alert(&self, target: Target, cx: &App) -> Option<Alert> {
        let index = self.endpoint_index(target.place.endpoint())?;
        let device = Device::read(self, index, cx)?;
        if device.holds(&target.place) != Holds::Here {
            return None;
        }
        let agents = device.agents_of(&target);
        let first = &agents.first()?.agent;
        let busy = agents.iter().any(|reading| reading.busy);
        let workspace = first.workspace().to_owned();
        let place = self.space_name(index, &workspace);
        let mut details = Vec::new();
        let title = match &target.what {
            What::Agent(_) => {
                let title = self
                    .listed_pane_name(first, cx)
                    .unwrap_or_else(|| first.name().to_owned());
                if title != first.name() {
                    details.push(first.name().to_owned());
                }
                details.extend(place);
                title
            }
            What::Space(_) => place.unwrap_or_else(|| first.name().to_owned()),
        };
        if self.endpoints.len() > 1 {
            details.push(self.endpoints[index].label.clone());
        }
        Some(Alert {
            workspace,
            title: fit(&title),
            detail: fit(&details.join(" · ")),
            state: if busy { State::Working } else { State::Armed },
            seen: Cell::new(None),
            target,
        })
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

    /// Follows the alerts' targets, and whether there is a card to show.
    pub(crate) fn poll_finish_alerts(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let due = self
            .menu
            .finish_alerts_looked
            .is_none_or(|at| now.saturating_duration_since(at) >= LOOK_EVERY);
        if due {
            self.menu.finish_alerts_looked = Some(now);
            self.see_finish_alerts(now, cx);
        }
        self.menu.finish_alerts = FinishAlerts::finished(cx).next().is_some();
    }

    /// Looks at every waiting alert's target, reading each device once.
    pub(crate) fn see_finish_alerts(&self, now: Instant, cx: &mut Context<Self>) {
        let changes: Vec<(Target, Change)> = {
            let app: &App = cx;
            let mut devices: HashMap<&str, Option<Device<'_>>> = HashMap::new();
            FinishAlerts::waiting(app)
                .filter_map(|alert| {
                    let endpoint = alert.target.place.endpoint();
                    let device = devices
                        .entry(endpoint)
                        .or_insert_with(|| Device::read(self, self.endpoint_index(endpoint)?, app))
                        .as_ref()?;
                    let change = alert.note(device.see(&alert.target)?, now)?;
                    Some((alert.target.clone(), change))
                })
                .collect()
        };
        if !changes.is_empty() {
            FinishAlerts::apply(cx, &changes);
        }
    }

    /// Where to go for `alert`: its agent, else the workspace it ran in.
    fn finish_alert_way(&self, alert: &Alert, cx: &App) -> Way {
        let Some(device) = self
            .endpoint_index(alert.target.place.endpoint())
            .and_then(|index| Device::read(self, index, cx))
        else {
            return Way::Gone;
        };
        match device.holds(&alert.target.place) {
            Holds::Unknown => return Way::Away,
            Holds::Replaced => return Way::Gone,
            Holds::Here => {}
        }
        match device.agents_of(&alert.target) {
            [only] => Way::Agent(only.agent.target()),
            // Of several, none is the one to open.
            _ if device.has_space(&alert.workspace) => Way::Workspace,
            _ => Way::Gone,
        }
    }

    /// Shows `agent` of the device `endpoint`, now or once its workspace is
    /// in front, or says why it cannot.
    fn open_finished_agent(
        &mut self,
        endpoint: &str,
        agent: &AgentTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let went = match agent {
            AgentTarget::Pane(_) => {
                self.open_listed_agent(endpoint, agent, window, cx);
                // The window stays where it is when it cannot switch device.
                self.endpoints[self.selected_endpoint].id == endpoint
            }
            AgentTarget::Core {
                workspace,
                terminal,
                ..
            } if t3::is_t3_thread(terminal) => {
                let forward = self.bring_core_workspace_forward(endpoint, workspace, cx);
                if forward && self.open_t3_thread(terminal, cx) != Some(t3::Opening::Accepted) {
                    return Err(fl!("core-terminals-t3-open-failed"));
                }
                forward
            }
            AgentTarget::Core { terminal, .. } => self
                .endpoint_index(endpoint)
                .zip(TerminalId::new(terminal.as_str()).ok())
                .is_some_and(|(index, terminal)| {
                    self.show_core_terminal_on(index, &terminal, window, cx)
                }),
        };
        went.then_some(()).ok_or_else(|| fl!("finish-alerts-away"))
    }

    /// Goes to what a finished alert is about and dismisses it. One that
    /// cannot be reached stays, and says why.
    pub(crate) fn open_finish_alert(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(alert) = FinishAlerts::finished(cx)
            .find(|alert| alert.target == *target)
            .cloned()
        else {
            return;
        };
        // An open menu or dialog holds the window where it is.
        if self.menu.page.is_some() {
            return;
        }
        let endpoint = target.place.endpoint();
        let refused = match self.finish_alert_way(&alert, cx) {
            Way::Agent(agent) => self.open_finished_agent(endpoint, &agent, window, cx).err(),
            Way::Workspace => {
                let to = NavigationTarget::Workspace(alert.workspace.as_str());
                (!self.navigate_endpoint(endpoint, to, cx)).then(|| fl!("finish-alerts-away"))
            }
            Way::Away => Some(fl!("finish-alerts-away")),
            Way::Gone => Some(fl!("finish-alerts-gone")),
        };
        match refused {
            Some(why) => self.show_flash(Flash::warning(why), cx),
            None => FinishAlerts::remove(cx, target),
        }
    }
}
