//! The state mods read, built from what the window already holds: each
//! listed host's sessions, Herdr 1's and the app's over Herdr 2 and tmux,
//! each workspace with its keeper and each tab and agent with its backend.
//! Usage and the pull request are not offered yet, so those topics read as
//! empty.

use crate::{SheprdWindow, state::ConnectionStatus};
use sheprd_backend::TerminalId;
use sheprd_client::protocol::AgentStatus as WireStatus;
use sheprd_mods::{Agent, AgentStatus, Backend, Focus, Host, Keeper, State, Tab, Workspace};
use sheprd_session::Keeper as SessionKeeper;

impl SheprdWindow {
    pub(crate) fn mods_state(&self) -> State {
        let mut state = State::default();
        // A kept workspace's tabs are the app's: the one shown is the
        // active group's.
        let kept_tab = self
            .kept_in_front()
            .and_then(|_| self.group_pick(self.active_group()?))
            .and_then(|pick| match pick {
                crate::browser::Pick::Page(tab) => Some(tab.number().to_string()),
                _ => None,
            });
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if !endpoint.enabled {
                continue;
            }
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            state.hosts.push(Host {
                id: endpoint.id.clone(),
                name: endpoint.label.clone(),
                connected: matches!(live.status, ConnectionStatus::Connected),
            });
            // Herdr 1's workspaces, then those the app keeps for Herdr 2 and tmux.
            let sessions = self.sessions(index);
            let selected = index == self.selected_endpoint;
            // The selected host's front is the window's; another host's is
            // the workspace its Herdr 1 reports focused.
            let front = if selected {
                self.browser_key().map(|(_, workspace)| workspace)
            } else {
                sessions
                    .herdr_1
                    .as_ref()
                    .and_then(|session| session.focused.clone())
            };
            for (keeper, session) in sessions.keyed() {
                for workspace in &session.workspaces {
                    let in_front = front.as_deref() == Some(workspace.id.as_str());
                    let shown = in_front.then_some(kept_tab.as_deref()).flatten();
                    state.workspaces.push(Workspace {
                        id: workspace.id.clone(),
                        host: endpoint.id.clone(),
                        name: workspace.label.clone(),
                        focused: in_front,
                        keeper: match keeper {
                            SessionKeeper::Herdr1 => Keeper::Herdr,
                            SessionKeeper::App => Keeper::Sheprd,
                        },
                        tabs: workspace
                            .tabs
                            .iter()
                            .map(|tab| Tab {
                                id: tab.id.clone(),
                                name: tab.label.clone(),
                                focused: tab.focused || shown == Some(tab.id.as_str()),
                                backend: self.tab_backend(keeper, &tab.id),
                            })
                            .collect(),
                    });
                }
                state
                    .agents
                    .extend(session.agents.iter().map(|agent| Agent {
                        id: agent.pane.clone(),
                        host: endpoint.id.clone(),
                        workspace: agent.workspace.clone(),
                        name: agent.name.clone(),
                        status: status(agent.status),
                        backend: pane_backend(keeper, &agent.pane),
                    }));
            }
            if selected {
                let workspace = front.as_deref().and_then(|id| sessions.workspace(id));
                // A kept workspace's tabs are the app's; Herdr 1 names its own.
                let tab = match self.kept_in_front() {
                    Some(_) => kept_tab.clone(),
                    None => live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_tab_id.clone()),
                };
                state.focus = Some(Focus {
                    host: endpoint.id.clone(),
                    workspace: front.clone(),
                    tab,
                    name: workspace.map(|workspace| workspace.label.clone()),
                    path: workspace
                        .map(|workspace| workspace.cwd.clone())
                        .filter(|path| !path.is_empty()),
                });
            }
        }
        state
    }
}

impl SheprdWindow {
    /// What runs a tab's terminals: Herdr 1 for its own tabs; for the
    /// app's, tmux when its panes are tmux's, else herdr-core.
    fn tab_backend(&self, keeper: SessionKeeper, tab: &str) -> Backend {
        match keeper {
            SessionKeeper::Herdr1 => Backend::Herdr,
            SessionKeeper::App => match tab.parse() {
                Ok(number) if self.core_terminals.tab_runs_tmux(number) => Backend::Tmux,
                _ => Backend::Core,
            },
        }
    }
}

/// What runs an agent's pane: an app-kept agent's pane is its terminal.
pub(super) fn pane_backend(keeper: SessionKeeper, pane: &str) -> Backend {
    match keeper {
        SessionKeeper::Herdr1 => Backend::Herdr,
        SessionKeeper::App if TerminalId::new(pane).is_ok_and(|id| id.is_tmux()) => Backend::Tmux,
        SessionKeeper::App => Backend::Core,
    }
}

fn status(status: WireStatus) -> AgentStatus {
    match status {
        WireStatus::Working => AgentStatus::Working,
        WireStatus::Blocked => AgentStatus::Blocked,
        WireStatus::Done => AgentStatus::Done,
        WireStatus::Idle | WireStatus::Unknown => AgentStatus::Idle,
    }
}
