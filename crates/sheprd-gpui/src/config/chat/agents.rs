//! `[chat] agents` and `[chat.host_agents]`: which installed agents the app
//! offers for chats on each host.
//!
//! - `[chat] agents` applies to this machine (local). Left out, every agent
//!   found locally is offered.
//! - `[chat.host_agents]` holds per-host overrides keyed by machine route
//!   (such as `"ssh:dev-box"` or `"wsl:Ubuntu"`). A remote host without an
//!   entry offers every agent its `sheprd-acp` reports installed.
//!
//! ```toml
//! [chat]
//! agents = ["pi"]
//!
//! [chat.host_agents]
//! "ssh:dev-box" = ["claude", "codex"]
//! ```
//!
//! The list only narrows what is offered: a chat started by name, as
//! `sheprd chat new codex` does, still starts.

use serde::Deserialize;
use sheprd_chat_protocol::Agent;
use sheprd_client::ConnectTarget;

/// Stable machine key for `[chat.host_agents]`: `None` for this computer
/// (which uses `[chat] agents`), or `Some(...)` matching
/// `sheprd_remote::teleport::Host::machine_identity()` for remote hosts.
pub(crate) fn host_key(target: &ConnectTarget) -> Option<String> {
    match target {
        ConnectTarget::Local | ConnectTarget::Session { .. } | ConnectTarget::Socket(_) => None,
        ConnectTarget::Ssh { target, .. } => Some(format!("ssh:{target}")),
        ConnectTarget::Wsl { distro, .. } => Some(format!("wsl:{distro}")),
        ConnectTarget::Demo { host } => Some(format!("demo:{host}")),
        #[cfg(feature = "cloud")]
        ConnectTarget::Cloud {
            provider,
            account,
            id,
            ..
        } => Some(format!("cloud:{provider:?}:{account}:{id}")),
    }
}

/// Stable machine key for a chat's [`crate::chat::Route`].
pub(crate) fn route_host_key(route: &crate::chat::Route) -> Option<String> {
    match route {
        crate::chat::Route::Local => None,
        crate::chat::Route::Ssh(target) => Some(format!("ssh:{target}")),
        crate::chat::Route::Remote(target) => host_key(target),
    }
}

impl crate::config::Features {
    pub(crate) fn chat_agent_enabled(&self, agent: Agent) -> bool {
        agent != Agent::Moltis || self.lumen
    }

    pub(crate) fn enabled_chat_agents(&self) -> impl Iterator<Item = Agent> {
        Agent::ALL
            .iter()
            .copied()
            .filter(|&agent| self.chat_agent_enabled(agent))
    }
}

impl crate::config::Config {
    /// Apply Labs to the saved allowlist without changing it or the host's
    /// cached inventory. An explicit Lumen-only list can offer no agents.
    pub(crate) fn chat_agents_for_host(&self, host: Option<&str>) -> ChatAgents {
        let allowed = self.chat.agents_for_host(host);
        if self.features.lumen {
            return allowed.clone();
        }
        ChatAgents::Only(
            self.features
                .enabled_chat_agents()
                .filter(|&agent| allowed.allows(agent))
                .collect(),
        )
    }
}

/// The agents chats are offered with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChatAgents {
    /// Every agent found on the host.
    #[default]
    All,
    /// Only these, in [`Agent::ALL`] order. Saved lists are never empty.
    Only(Vec<Agent>),
}

impl ChatAgents {
    /// The allowlist naming `agents`; every agent named is the same as none.
    pub fn only(agents: &[Agent]) -> Self {
        let picked: Vec<Agent> = Agent::ALL
            .iter()
            .copied()
            .filter(|agent| agents.contains(agent))
            .collect();
        if picked.is_empty() || picked.len() == Agent::ALL.len() {
            Self::All
        } else {
            Self::Only(picked)
        }
    }

    pub fn allows(&self, agent: Agent) -> bool {
        match self {
            Self::All => true,
            Self::Only(agents) => agents.contains(&agent),
        }
    }

    /// `agents` without those the list leaves out, in their order.
    pub fn filter(&self, agents: &[Agent]) -> Vec<Agent> {
        agents
            .iter()
            .copied()
            .filter(|&agent| self.allows(agent))
            .collect()
    }

    /// The list with `agent` offered or not. The last agent offered stays,
    /// as a list of none would offer no chat at all.
    #[cfg(test)]
    pub fn toggled(&self, agent: Agent) -> Self {
        self.toggled_among(agent, Agent::ALL)
    }

    /// The list with `agent` toggled among `available` (the agents installed
    /// on a host). Keeps at least one agent in `available` enabled, and
    /// collapses back to [`Self::All`] once every agent in `available` is on.
    pub fn toggled_among(&self, agent: Agent, available: &[Agent]) -> Self {
        let universe: Vec<Agent> = Agent::ALL
            .iter()
            .copied()
            .filter(|known| available.contains(known))
            .collect();
        if universe.is_empty() || !universe.contains(&agent) {
            return self.clone();
        }
        let mut active: Vec<Agent> = universe
            .iter()
            .copied()
            .filter(|known| self.allows(*known))
            .collect();
        if active.contains(&agent) {
            if active.len() == 1 {
                return self.clone();
            }
            active.retain(|known| *known != agent);
        } else {
            active.push(agent);
        }
        if active.len() == universe.len() {
            Self::All
        } else {
            Self::only(&active)
        }
    }

    /// The config value: `None` removes the key, so every agent shows.
    pub(crate) fn value(&self) -> Option<toml_edit::Value> {
        match self {
            Self::All => None,
            Self::Only(agents) => Some(
                agents
                    .iter()
                    .map(|agent| agent.name())
                    .collect::<toml_edit::Array>()
                    .into(),
            ),
        }
    }
}

impl<'de> Deserialize<'de> for ChatAgents {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let names = Vec::<String>::deserialize(deserializer)?;
        let mut agents = Vec::with_capacity(names.len());
        for name in names {
            let agent = name
                .parse::<Agent>()
                .map_err(|_| serde::de::Error::unknown_variant(&name, Agent::NAMES))?;
            agents.push(agent);
        }
        Ok(Self::only(&agents))
    }
}
