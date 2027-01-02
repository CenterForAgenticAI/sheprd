//! What a host has to land in. A terminal Pi is installed where the build
//! its backend starts is: Herdr 1 always starts the stock one, every other
//! backend the build `[chat] pi_program` picks.

use super::{Agent, AgentKind, Backend, Landing, Picker, chat_binaries};
use crate::teleport::Host;
use sheprd_chat_protocol::PiProgram;
use std::sync::atomic::AtomicBool;

/// The agents found on a host.
#[derive(Clone, Debug, Default)]
pub(crate) struct Installed {
    /// Those Herdr 1 can start, in [`AgentKind::ALL`] order.
    pub(super) herdr1: Vec<AgentKind>,
    /// Those every other backend can start, in the same order.
    pub(super) others: Vec<AgentKind>,
    pub(super) chats: Vec<Agent>,
}

impl Installed {
    /// Every agent, for a host that could not be looked at.
    pub(super) fn every() -> Self {
        Self {
            herdr1: AgentKind::ALL.to_vec(),
            others: AgentKind::ALL.to_vec(),
            // Built-in availability must come from this host’s ACP probe.
            chats: Agent::ALL
                .iter()
                .copied()
                .filter(|agent| *agent != Agent::Moltis)
                .collect(),
        }
    }

    /// The agents whose programs are among `found`.
    pub(super) fn of(found: &[String], pi_program: Option<PiProgram>) -> Self {
        Self {
            herdr1: AgentKind::startable(found, None),
            others: AgentKind::startable(found, pi_program),
            chats: Agent::ALL
                .iter()
                .copied()
                .filter(|agent| {
                    chat_binaries(*agent).any(|bin| found.iter().any(|binary| binary == bin))
                })
                .collect(),
        }
    }

    /// The terminal agents `backend` can start.
    fn on(&self, backend: Backend) -> &[AgentKind] {
        if backend == Backend::HERDR {
            &self.herdr1
        } else {
            &self.others
        }
    }

    /// Whether any backend can start `kind`.
    pub(super) fn any(&self, kind: AgentKind) -> bool {
        self.herdr1.contains(&kind) || self.others.contains(&kind)
    }
}

/// The terminal and chat agents installed on `host`, a terminal Pi outside
/// Herdr 1 as the build `pi_program` picks.
pub(super) fn installed_on(
    host: &Host,
    pi_program: Option<PiProgram>,
    cancelled: &AtomicBool,
) -> sheprd_client::Result<Installed> {
    let mut binaries = AgentKind::ALL
        .map(|kind| kind.start_program(pi_program))
        .to_vec();
    // A Pi chat runs any build, so the stock one is among these.
    for agent in Agent::ALL {
        for binary in chat_binaries(*agent) {
            if !binaries.contains(&binary) {
                binaries.push(binary);
            }
        }
    }
    let found = host.installed_programs(&binaries, cancelled)?;
    Ok(Installed::of(&found, pi_program))
}

impl Picker {
    /// The landings to show for `backend`, the terminal first. While the
    /// host is looked at, the chosen agent shows alone so the remembered
    /// pick is visible.
    pub(crate) fn offered(&self, backend: Backend) -> Vec<Landing> {
        let agents = match &self.installed {
            Some(installed) => installed.on(backend).to_vec(),
            None => self.chosen.agent().into_iter().collect(),
        };
        std::iter::once(Landing::Terminal)
            .chain(agents.into_iter().map(Landing::Agent))
            .collect()
    }

    /// Where a checkout on `backend` lands: the choice, or the shell where
    /// `backend` cannot start the chosen agent. The choice itself stays, so
    /// going back to a backend that can start it finds it still picked.
    pub(crate) fn chosen_on(&self, backend: Backend) -> Landing {
        match (self.chosen, &self.installed) {
            (Landing::Agent(kind), Some(installed)) if !installed.on(backend).contains(&kind) => {
                Landing::Terminal
            }
            _ => self.chosen,
        }
    }

    /// Choose `landing` when `backend` offers it.
    pub(crate) fn choose(&mut self, landing: Landing, backend: Backend) -> bool {
        let offered =
            self.offered(backend).contains(&landing) || self.offered_chats().contains(&landing);
        if offered {
            self.chosen = landing;
        }
        offered
    }
}
