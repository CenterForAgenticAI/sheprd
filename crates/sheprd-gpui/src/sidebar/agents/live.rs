//! What an agent is doing, read from its chat rather than from the daemon's
//! copy whenever this window is attached to that chat: `sheprd-acp` knows
//! when a prompt goes out, when its turn ends, and what it asks, so rows,
//! tabs, workspaces, and the Overview show that at once and agree. An agent
//! with no chat here, or one only observed, keeps the daemon's status.
//!
//! What an ended turn left running, such as a background shell, reads as
//! working, each place by what else it can show: see [`Reading`]. Only looks
//! change here. `sheprd-acp` still reports the turn alone, which releases its
//! locks, ends waits on the agent, and lets "finished" notifications fire
//! once.

use super::listed::Listed;
use crate::{
    SheprdWindow,
    chat::{ChatInput, chats::ChatPane, drafts::Place},
    core_terminals::Host,
    session_model::Sessions,
};
use sheprd_backend::{TerminalId, TerminalInfo};
use sheprd_chat_protocol::Standing;
use sheprd_client::protocol::{AgentStatus, ClientShellAgent, ClientShellSnapshot, ClientShellTab};
use sheprd_session::{Keeper, session::most_pressing};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// One agent's status, and what its chat still runs past the turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Reading {
    /// How many of `running` are monitors.
    monitors: usize,
    /// Everything the agent started that still runs.
    running: usize,
    /// The turn's status, whatever runs on after it.
    turn: AgentStatus,
}

impl Reading {
    fn reported(status: AgentStatus) -> Self {
        Self {
            monitors: 0,
            running: 0,
            turn: status,
        }
    }

    /// The agent's chat, while attached, else `reported`. `rest` is what the
    /// daemon will call the agent once it hears that its turn ended.
    fn of(chat: Option<&ChatPane>, reported: AgentStatus, rest: AgentStatus) -> Self {
        let Some(chat) = chat.filter(|chat| chat.attached()) else {
            return Self::reported(reported);
        };
        let transcript = chat.session.transcript();
        Self {
            monitors: crate::sidebar::monitors::running(transcript),
            running: transcript.still_running(),
            // An observed agent's log does not say when it waits or ends.
            turn: match chat.input() {
                ChatInput::Composer => turn_status(reported, transcript.standing(), rest),
                ChatInput::ReadOnly | ChatInput::Terminal => reported,
            },
        }
    }

    /// For the Overview, which sorts agents by what the person owes them: a
    /// shell left running does not make a finished turn unfinished.
    pub(crate) fn turn(self) -> AgentStatus {
        self.turn
    }

    /// For the agent's own row, whose unread dot says a turn finished.
    fn row(self) -> AgentStatus {
        self.turn.while_running(self.running)
    }

    /// For its tab, which has only its status to say a turn finished.
    fn tab(self) -> AgentStatus {
        self.unless_done(self.running)
    }

    /// For its workspace, as its tab, but a monitor alone leaves the slot to
    /// the pulse that says so (`sidebar::monitors`).
    fn workspace(self) -> AgentStatus {
        self.unless_done(self.running.saturating_sub(self.monitors))
    }

    fn unless_done(self, running: usize) -> AgentStatus {
        match self.turn {
            AgentStatus::Done => AgentStatus::Done,
            turn => turn.while_running(running),
        }
    }
}

/// The status of an agent whose chat stands at `standing`. The daemon alone
/// knows whether a finished turn was seen, so an agent at rest keeps its
/// `reported` idle or done, and shows `rest` until the daemon hears.
fn turn_status(reported: AgentStatus, standing: Standing, rest: AgentStatus) -> AgentStatus {
    match standing {
        standing if standing.needs_user() => AgentStatus::Blocked,
        Standing::Working => AgentStatus::Working,
        Standing::Idle | Standing::Exited => match reported {
            AgentStatus::Blocked | AgentStatus::Working => rest,
            AgentStatus::Unknown => AgentStatus::Idle,
            AgentStatus::Done | AgentStatus::Idle => reported,
        },
        _ => reported,
    }
}

/// What Herdr 1 calls an agent whose turn ended: done until seen. Herdr 2
/// has no such state of its own and says idle.
fn rest(herdr_1: bool, focused: bool) -> AgentStatus {
    if herdr_1 && !focused {
        AgentStatus::Done
    } else {
        AgentStatus::Idle
    }
}

/// The status of a tab or workspace holding `agents`, each given as the
/// daemon reported it and as it shows: the daemon's own, `reported`, unless
/// one of them shows something else. Work outranks a finished turn here, as
/// in every session, so one agent's unread mark never hides another at work.
fn rollup(
    reported: AgentStatus,
    agents: impl IntoIterator<Item = (AgentStatus, AgentStatus)>,
) -> AgentStatus {
    let mut changed = false;
    let top = most_pressing(
        agents
            .into_iter()
            .inspect(|(told, shown)| changed |= told != shown)
            .map(|(_, shown)| shown),
    );
    if changed { top } else { reported }
}

impl SheprdWindow {
    /// The status `agent`'s row shows, of the host at `index`.
    pub(crate) fn listed_status(&self, index: usize, agent: &Listed<'_>) -> AgentStatus {
        Reading::of(
            self.listed_chat_pane(index, agent),
            agent.status(),
            rest(!agent.is_core(), agent.focused()),
        )
        .row()
    }

    /// The chat pane of `agent`, while this window attaches to it.
    /// The window's Herdr 1 chats are those of its selected host, whose pane
    /// ids another host may repeat; a herdr-core chat's key names its host.
    pub(crate) fn listed_chat_pane(&self, index: usize, agent: &Listed<'_>) -> Option<&ChatPane> {
        let pane = match self.listed_draft_place(index, agent)? {
            Place::Herdr { pane, .. } if index == self.selected_endpoint => pane,
            Place::Herdr { .. } => return None,
            Place::Core { key } => key,
        };
        self.chats.pane(&pane)
    }

    /// What a Herdr 1 agent of the host at `index` is doing.
    pub(crate) fn herdr_reading(&self, index: usize, agent: &ClientShellAgent) -> Reading {
        Reading::of(
            (index == self.selected_endpoint)
                .then(|| self.chats.pane(&agent.pane_id))
                .flatten(),
            agent.agent_status,
            rest(true, agent.focused),
        )
    }

    /// What the agent in a terminal of `host`'s herdr-core is doing.
    pub(crate) fn core_reading(&self, host: &Host, info: &TerminalInfo) -> Reading {
        Reading::of(
            self.chats
                .pane(&crate::chat::core_pane::key_on(host, &info.id)),
            info.agent,
            rest(false, false),
        )
    }

    /// The status a Herdr 1 tab of the selected host shows.
    pub(crate) fn herdr_tab_status(
        &self,
        snapshot: &ClientShellSnapshot,
        tab: &ClientShellTab,
    ) -> AgentStatus {
        let agents = snapshot
            .agents
            .iter()
            .filter(|agent| agent.tab_id == tab.tab_id)
            .map(|agent| {
                let reading = self.herdr_reading(self.selected_endpoint, agent);
                (agent.agent_status, reading.tab())
            });
        rollup(tab.agent_status, agents)
    }

    /// The status a tab of `host`'s herdr-core shows, whose core reports
    /// `reported` for its `terminals` together.
    pub(crate) fn core_tab_status(
        &self,
        host: &Host,
        reported: AgentStatus,
        terminals: &[&TerminalId],
    ) -> AgentStatus {
        let agents = terminals
            .iter()
            .filter_map(|terminal| self.core_terminals.reported(host, terminal))
            .map(|info| (info.agent, self.core_reading(host, info).tab()));
        rollup(reported, agents)
    }

    /// [`Self::sessions`] as the window shows them: for looks only, as what
    /// acts on an agent's status follows the daemon's. The same sessions
    /// when no chat says otherwise.
    pub(crate) fn shown_sessions(&self, index: usize) -> Sessions {
        let mut sessions = self.sessions(index);
        if self.chats.panes().next().is_none() {
            return sessions;
        }
        let Some(endpoint) = self.endpoints.get(index) else {
            return sessions;
        };
        let host = Host::of(&crate::browser::scope(endpoint));
        let slots = [
            (Keeper::Herdr1, &mut sessions.herdr_1),
            (Keeper::App, &mut sessions.core),
        ];
        for (keeper, slot) in slots {
            let Some(session) = slot else {
                continue;
            };
            let readings: Vec<Reading> = session
                .agents
                .iter()
                .map(|agent| {
                    let chat = match keeper {
                        Keeper::Herdr1 if index == self.selected_endpoint => {
                            self.chats.pane(&agent.pane)
                        }
                        Keeper::Herdr1 => None,
                        Keeper::App => TerminalId::new(agent.pane.as_str())
                            .ok()
                            .map(|terminal| crate::chat::core_pane::key_on(&host, &terminal))
                            .and_then(|key| self.chats.pane(&key)),
                    };
                    Reading::of(
                        chat,
                        agent.status,
                        rest(keeper == Keeper::Herdr1, agent.focused),
                    )
                })
                .collect();
            let as_told = session
                .agents
                .iter()
                .zip(&readings)
                .all(|(agent, reading)| *reading == Reading::reported(agent.status));
            if !as_told {
                show(Arc::make_mut(session), &readings);
            }
        }
        sessions
    }

    /// What the attached chats say that a cached sidebar, tab strip, or
    /// hosted layout shows, as one number: one that stays the same needs no
    /// redraw. Read on every poll, so it allocates nothing.
    pub(crate) fn chat_marks_stamp(&self) -> u64 {
        self.chats
            .panes()
            .filter(|chat| chat.attached())
            .map(|chat| {
                let transcript = chat.session.transcript();
                let mut hasher = DefaultHasher::new();
                (
                    &chat.target.pane_id,
                    transcript.standing(),
                    transcript.still_running(),
                    crate::sidebar::monitors::running(transcript),
                )
                    .hash(&mut hasher);
                hasher.finish()
            })
            // A sum, so the panes' order does not count.
            .fold(0, u64::wrapping_add)
    }
}

/// Puts the `readings` of `session`'s agents, in their order, on the agents,
/// their tabs, and their workspaces.
fn show(session: &mut sheprd_session::Session, readings: &[Reading]) {
    let agents = &session.agents;
    for workspace in &mut session.workspaces {
        let inside = || {
            agents
                .iter()
                .zip(readings)
                .filter(|(agent, _)| agent.workspace == workspace.id)
        };
        let status = rollup(
            workspace.status,
            inside().map(|(agent, reading)| (agent.status, reading.workspace())),
        );
        for tab in &mut workspace.tabs {
            let agents = inside().filter(|(agent, _)| agent.tab == tab.id);
            tab.status = rollup(
                tab.status,
                agents.map(|(agent, reading)| (agent.status, reading.tab())),
            );
        }
        workspace.status = status;
    }
    for (agent, reading) in session.agents.iter_mut().zip(readings) {
        agent.status = reading.row();
    }
}

#[cfg(test)]
mod tests;
