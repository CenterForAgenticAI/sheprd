//! Per-host inventory reported by `sheprd-acp agents --json`: which built-in
//! agents are installed on that host, together with the models, thinking
//! levels, modes, and last picks each agent last reported there.

use serde::{Deserialize, Serialize};

use crate::{
    Agent, Choice, ConfigOption, Modes, OptionCategory, OptionKind, OptionValue, Settings,
};

/// Upper bound for the JSON printed by `sheprd-acp agents --json`: room for
/// every built-in agent with a large model catalog while keeping probes bounded.
pub const MAX_INVENTORY_BYTES: usize = 512 * 1024;

/// Everything `sheprd-acp agents --json` knows about a single installed agent
/// on its host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentInfo {
    // Discovery advertises the public CLI name, even on mixed-version hosts.
    #[serde(serialize_with = "serialize_name")]
    pub agent: Agent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Modes>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ConfigOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<Settings>,
}

fn serialize_name<S: serde::Serializer>(agent: &Agent, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(agent.name())
}

impl AgentInfo {
    /// An installed agent whose session options have not been cached yet.
    pub fn bare(agent: Agent) -> Self {
        Self {
            agent,
            modes: None,
            options: Vec::new(),
            picked: None,
        }
    }

    /// The model selector option this agent last reported, if any.
    pub fn model_option(&self) -> Option<&ConfigOption> {
        self.options
            .iter()
            .find(|option| option.category == OptionCategory::Model)
    }

    /// The choice id last picked for `option_id` on this host, if any.
    pub fn picked_choice(&self, option_id: &str) -> Option<&str> {
        self.picked
            .as_ref()?
            .options
            .iter()
            .find(|setting| setting.id == option_id)
            .and_then(|setting| match &setting.value {
                OptionValue::Choice { id } => Some(id.as_str()),
                OptionValue::Toggle { .. } => None,
            })
    }

    /// The display name of the active value for `option`, preferring the
    /// host's last pick when `option` still accepts it.
    pub fn active_choice_name(&self, option: &ConfigOption) -> String {
        if let Some(picked) = self.picked_choice(&option.id)
            && let OptionKind::Select { choices, .. } = &option.kind
            && let Some(choice) = choices.iter().find(|choice| choice.id == picked)
        {
            return choice.name.clone();
        }
        option.current_name()
    }

    /// All model choices this agent last reported on its host.
    pub fn model_choices(&self) -> &[Choice] {
        match self.model_option().map(|option| &option.kind) {
            Some(OptionKind::Select { choices, .. }) => choices,
            _ => &[],
        }
    }

    /// The active model's display name (last picked if valid, else default).
    pub fn current_model(&self) -> Option<String> {
        let option = self.model_option()?;
        Some(self.active_choice_name(option))
    }

    /// The thinking-level selector option this agent last reported, if any.
    pub fn thought_level_option(&self) -> Option<&ConfigOption> {
        self.options
            .iter()
            .find(|option| option.category == OptionCategory::ThoughtLevel)
    }

    /// The permission modes this agent last reported, either as a `Mode`
    /// config option or as legacy [`Modes`].
    pub fn mode_names(&self) -> Vec<&str> {
        if let Some(option) = self
            .options
            .iter()
            .find(|option| option.category == OptionCategory::Mode)
            && let OptionKind::Select { choices, .. } = &option.kind
        {
            return choices.iter().map(|choice| choice.name.as_str()).collect();
        }
        self.modes
            .as_ref()
            .map(|modes| {
                modes
                    .available
                    .iter()
                    .map(|mode| mode.name.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The installed agents and cached capabilities a host's `sheprd-acp` reports.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct HostAgents {
    #[serde(default)]
    pub agents: Vec<AgentInfo>,
}

/// Raw wire shape used by [`HostAgents::parse`] so each entry's agent name is
/// inspected before decoding its capabilities: an unknown future agent (or an
/// unknown future option shape) never discards models and modes for known
/// agents.
#[derive(Deserialize)]
struct RawHostAgents {
    #[serde(default)]
    agents: Vec<serde_json::Value>,
}

fn decode_known_agent(mut entry: serde_json::Value) -> Option<AgentInfo> {
    let map = entry.as_object_mut()?;
    let agent = map.get("agent")?.as_str()?.parse::<Agent>().ok()?;
    let modes = map
        .remove("modes")
        .and_then(|value| serde_json::from_value::<Option<Modes>>(value).ok())
        .flatten();
    let options = map
        .remove("options")
        .and_then(|value| match value {
            serde_json::Value::Array(items) => Some(
                items
                    .into_iter()
                    .filter_map(|item| serde_json::from_value::<ConfigOption>(item).ok())
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    let picked = map
        .remove("picked")
        .and_then(|value| serde_json::from_value::<Option<Settings>>(value).ok())
        .flatten();
    Some(AgentInfo {
        agent,
        modes,
        options,
        picked,
    })
}

impl HostAgents {
    /// Wraps a plain list of installed agents (as from an older `sheprd-acp
    /// agents` without `--json`), normalized to [`Agent::ALL`] order.
    pub fn from_agents(agents: impl IntoIterator<Item = Agent>) -> Self {
        let listed: Vec<Agent> = agents.into_iter().collect();
        let agents = Agent::ALL
            .iter()
            .copied()
            .filter(|agent| listed.contains(agent))
            .map(AgentInfo::bare)
            .collect();
        Self { agents }
    }

    /// Decodes `sheprd-acp agents --json`, skipping unknown agent names before
    /// decoding their capabilities and deduplicating in [`Agent::ALL`] order.
    pub fn parse(bytes: &[u8]) -> serde_json::Result<Self> {
        let raw: RawHostAgents = serde_json::from_slice(bytes)?;
        let mut known: Vec<AgentInfo> = raw
            .agents
            .into_iter()
            .filter_map(decode_known_agent)
            .collect();
        let mut ordered = Vec::with_capacity(known.len());
        for &agent in Agent::ALL {
            if let Some(position) = known.iter().position(|info| info.agent == agent) {
                ordered.push(known.swap_remove(position));
            }
        }
        Ok(Self { agents: ordered })
    }

    /// Installed agents in [`Agent::ALL`] order.
    pub fn agent_list(&self) -> Vec<Agent> {
        self.agents.iter().map(|info| info.agent).collect()
    }

    /// Cached info for `agent`, if installed on this host.
    pub fn get(&self, agent: Agent) -> Option<&AgentInfo> {
        self.agents.iter().find(|info| info.agent == agent)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{Mode, Setting};

    fn model_option(current: &str) -> ConfigOption {
        ConfigOption {
            category: OptionCategory::Model,
            description: None,
            id: "model".to_owned(),
            kind: OptionKind::Select {
                choices: vec![
                    Choice {
                        description: None,
                        group: None,
                        id: "sonnet".to_owned(),
                        name: "Claude Sonnet".to_owned(),
                    },
                    Choice {
                        description: None,
                        group: None,
                        id: "opus".to_owned(),
                        name: "Claude Opus".to_owned(),
                    },
                ],
                current: current.to_owned(),
            },
            name: "Model".to_owned(),
        }
    }

    #[test]
    fn parse_orders_deduplicates_and_skips_unknown_agents() {
        let json = br#"{
            "agents": [
                {"agent": "pi"},
                {
                    "agent": "future-agent",
                    "options": [{"id": "temp", "name": "Temp", "kind": {"type": "slider", "min": 0}}],
                    "modes": {"unexpected": true}
                },
                {
                    "agent": "claude",
                    "options": [
                        {"id": "future", "name": "Future", "kind": {"type": "slider", "min": 0}},
                        {
                            "category": "model",
                            "id": "model",
                            "name": "Model",
                            "kind": {
                                "type": "select",
                                "current": "sonnet",
                                "choices": [{"id": "sonnet", "name": "Claude Sonnet"}]
                            }
                        }
                    ]
                },
                {"agent": "pi"}
            ]
        }"#;
        let parsed = HostAgents::parse(json).unwrap();
        assert_eq!(parsed.agent_list(), [Agent::Claude, Agent::Pi]);
        let claude = parsed.get(Agent::Claude).unwrap();
        assert_eq!(claude.current_model().as_deref(), Some("Claude Sonnet"));
        assert_eq!(claude.model_choices().len(), 1);
    }

    #[test]
    fn agent_info_resolves_picked_model_and_modes() {
        let info = AgentInfo {
            agent: Agent::Claude,
            modes: Some(Modes {
                available: vec![
                    Mode {
                        description: None,
                        id: "default".to_owned(),
                        name: "Default".to_owned(),
                    },
                    Mode {
                        description: None,
                        id: "plan".to_owned(),
                        name: "Plan".to_owned(),
                    },
                ],
                current: "default".to_owned(),
            }),
            options: vec![model_option("sonnet")],
            picked: Some(Settings {
                model: None,
                agent: "claude".to_owned(),
                mode: None,
                options: vec![Setting {
                    id: "model".to_owned(),
                    value: OptionValue::Choice {
                        id: "opus".to_owned(),
                    },
                }],
                auto_accept: false,
            }),
        };
        assert_eq!(info.current_model().as_deref(), Some("Claude Opus"));
        assert_eq!(info.model_choices().len(), 2);
        assert_eq!(info.mode_names(), ["Default", "Plan"]);

        let roundtrip = HostAgents::parse(
            &serde_json::to_vec(&HostAgents {
                agents: vec![info.clone()],
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(roundtrip.get(Agent::Claude), Some(&info));
    }
}
