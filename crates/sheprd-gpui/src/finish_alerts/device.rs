//! One device as a window sees it now, read once for all of its alerts.

use super::{
    Seen,
    target::{Place, Target, What},
};
use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store, scope},
    core_terminals::Host,
    notification_mutes::Daemon,
    sidebar::Listed,
};
use gpui::App;
use sheprd_backend::{AgentStatus, RunState, TerminalId};
use sheprd_client::protocol::ClientShellSnapshot;
use std::collections::HashMap;

/// Whether what a device shows is what a target's ID was given out by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    Here,
    /// Another process answers in its place, so the target is gone.
    Replaced,
    /// Not connected, or to another session, which says nothing about it.
    Unknown,
}

#[derive(Clone, Copy)]
pub(super) struct Reading<'a> {
    pub(super) agent: Listed<'a>,
    /// Working, or waiting for the user in the middle of its work.
    pub(super) busy: bool,
}

pub(super) struct Device<'a> {
    window: &'a SheprdWindow,
    cx: &'a App,
    daemon: Daemon,
    scope: Scope,
    host: Host,
    /// Herdr 1's, while it answers.
    snapshot: Option<&'a ClientShellSnapshot>,
    /// The herdr-core's ID, while it answers.
    core: Option<&'a str>,
    /// Its agents, whatever the panel's view hides: Herdr 1's by pane,
    panes: HashMap<&'a str, Reading<'a>>,
    /// Herdr 2's by terminal,
    terminals: HashMap<&'a str, Reading<'a>>,
    /// and both by workspace.
    spaces: HashMap<&'a str, Vec<Reading<'a>>>,
}

impl<'a> Device<'a> {
    pub(super) fn read(window: &'a SheprdWindow, index: usize, cx: &'a App) -> Option<Self> {
        let endpoint = window.endpoints.get(index)?;
        let live = window.live_at(index);
        let scope = scope(endpoint);
        let host = Host::of(&scope);
        let snapshot = live
            .snapshot
            .as_deref()
            .filter(|_| live.status.is_connected());
        let herdr_1 = snapshot.into_iter().flat_map(|snapshot| {
            let agents = snapshot.agents.iter();
            agents.map(move |agent| Listed::Herdr1 { agent, snapshot })
        });
        let core = window
            .listed_core_agents(index)
            .filter(|core| core.answers)
            .into_iter()
            .flat_map(|core| core.agents)
            .map(Listed::Core);
        let readings = herdr_1.chain(core).map(|agent| Reading {
            busy: matches!(
                window.listed_status(index, &agent),
                AgentStatus::Working | AgentStatus::Blocked
            ),
            agent,
        });
        let (mut panes, mut terminals) = (HashMap::new(), HashMap::new());
        let mut spaces: HashMap<_, Vec<_>> = HashMap::new();
        for reading in readings {
            let agent = &reading.agent;
            match agent {
                Listed::Herdr1 { .. } => panes.insert(agent.id(), reading),
                Listed::Core(_) => terminals.insert(agent.id(), reading),
            };
            spaces.entry(agent.workspace()).or_default().push(reading);
        }
        Some(Self {
            core: window.core_terminals.core_id(&host),
            daemon: Daemon::of(endpoint),
            window,
            cx,
            scope,
            host,
            snapshot,
            panes,
            terminals,
            spaces,
        })
    }

    pub(super) fn holds(&self, place: &Place) -> Holds {
        let same = match place {
            Place::Herdr1 { daemon, boot } => match self.snapshot {
                Some(snapshot) if *daemon == self.daemon => snapshot.boot_id == *boot,
                _ => return Holds::Unknown,
            },
            Place::Core { scope, core, .. } => match self.core {
                Some(id) if *scope == self.scope => id == core,
                _ => return Holds::Unknown,
            },
            Place::App { scope, .. } => {
                let kept = self.window.core_terminals.session_of(&self.scope).is_some()
                    && self.window.core_terminals.answers(&self.host);
                if *scope != self.scope || !kept {
                    return Holds::Unknown;
                }
                true
            }
        };
        if same { Holds::Here } else { Holds::Replaced }
    }

    /// The agents `target` waits for. Only for one held [`Holds::Here`].
    pub(super) fn agents_of(&self, target: &Target) -> &[Reading<'a>] {
        let agents = match (&target.what, &target.place) {
            (What::Space(id), _) => {
                return self.spaces.get(id.as_str()).map_or(&[], Vec::as_slice);
            }
            (What::Agent(id), Place::Herdr1 { .. }) => self.panes.get(id.as_str()),
            (What::Agent(id), Place::Core { .. } | Place::App { .. }) => {
                self.terminals.get(id.as_str())
            }
        };
        agents.map_or(&[], std::slice::from_ref)
    }

    /// What this window sees of `target`; `None` while whatever runs it does
    /// not answer, which says nothing about its agents.
    pub(super) fn see(&self, target: &Target) -> Option<Seen> {
        match self.holds(&target.place) {
            Holds::Unknown => return None,
            Holds::Replaced => return Some(Seen::Gone),
            Holds::Here => {}
        }
        let agents = self.agents_of(target);
        if agents.iter().any(|reading| reading.busy) {
            return Some(Seen::Busy);
        }
        // Another daemon of the host answering says nothing about this one's.
        if !self.answers(target) {
            return None;
        }
        // With no agent left, it finished by exiting if its place still stands.
        let rests = !agents.is_empty() || self.stands(target);
        Some(if rests { Seen::Resting } else { Seen::Gone })
    }

    /// Whether every daemon that runs `target` answers.
    fn answers(&self, target: &Target) -> bool {
        let core = &self.window.core_terminals;
        match (&target.what, &target.place) {
            (What::Agent(_), Place::Herdr1 { .. } | Place::Core { .. }) => true,
            (What::Agent(id), Place::App { .. }) => TerminalId::new(id.as_str())
                .is_ok_and(|terminal| core.answers_for(&self.host, &terminal)),
            // A daemon that does not answer lists no agents, nor does one
            // not read yet, so theirs may still work.
            (What::Space(id), _) => self.cx.try_global::<Store>().is_none_or(|store| {
                store
                    .in_scope(&self.scope)
                    .filter(|tab| tab.workspace_id == *id)
                    .filter_map(|tab| match &tab.location {
                        Some(Location::CoreTerminal {
                            panes,
                            observe: false,
                            ..
                        }) => Some(panes.terminals()),
                        _ => None,
                    })
                    .flatten()
                    .all(|terminal| {
                        core.answers_for(&self.host, terminal) && core.has_list(&self.host)
                    })
            }),
        }
    }

    /// Whether the pane, terminal, or workspace of `target` is still there.
    fn stands(&self, target: &Target) -> bool {
        match (&target.what, &target.place) {
            (What::Agent(id), Place::Herdr1 { .. }) => self
                .snapshot
                .is_some_and(|snapshot| snapshot.panes.iter().any(|pane| pane.pane_id == *id)),
            (What::Agent(id), Place::Core { .. } | Place::App { .. }) => {
                TerminalId::new(id.as_str())
                    .ok()
                    .and_then(|terminal| self.window.core_terminals.reported(&self.host, &terminal))
                    .is_some_and(|info| match info.state {
                        // One that was the terminal's own program ends it.
                        RunState::Running | RunState::Exited(_) => true,
                        // Its daemon stopped under it.
                        RunState::Lost => false,
                    })
            }
            (What::Space(id), _) => self.has_space(id),
        }
    }

    pub(super) fn has_space(&self, id: &str) -> bool {
        self.snapshot
            .is_some_and(|snapshot| snapshot.workspaces.iter().any(|w| w.workspace_id == id))
            || self
                .window
                .core_terminals
                .session_of(&self.scope)
                .is_some_and(|session| session.workspace(id).is_some())
    }
}
