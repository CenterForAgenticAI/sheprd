//! Declarative demo scenarios (TOML files and built-in named scenarios),
//! deterministic seed PRNG, launch options, manual/auto clock mode, forced
//! agent states, and server statistics.

use crate::scenario::Preset;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// How the demo's simulation clock advances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockMode {
    /// Background thread ticks every 500 ms.
    #[default]
    Auto,
    /// Nothing moves until `sheprd demo tick [N]` or `Server::tick(n)`.
    Manual,
}

impl ClockMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Self::Auto),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// Deterministic state an agent can be placed into via `sheprd demo set`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Working,
    Blocked,
    Done,
    Idle,
    Failed,
}

impl AgentState {
    pub const ALL: [Self; 5] = [
        Self::Working,
        Self::Blocked,
        Self::Done,
        Self::Idle,
        Self::Failed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Done => "done",
            Self::Idle => "idle",
            Self::Failed => "failed",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|state| state.name().eq_ignore_ascii_case(name))
    }
}

/// Default deterministic seed used when `--seed` is not explicitly provided.
pub const DEFAULT_SEED: u64 = 42;

/// Validates that a host or project name from a scenario file is a single safe
/// path component that cannot escape the demo profile folder.
pub fn validate_safe_name(name: &str) -> Result<(), crate::Error> {
    if name.is_empty()
        || name.len() > 64
        || name == "."
        || name == ".."
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(crate::Error::ScenarioFile(format!(
            "invalid scenario host or project name {name:?}: must be 1..=64 ASCII [A-Za-z0-9._-] characters and not start with '.'"
        )));
    }
    Ok(())
}

/// Persisted launch configuration for a demo profile (`options.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchOptions {
    pub preset: Preset,
    /// Built-in scenario name (`tour`, `pr-failing-checks`, ...) or path to a
    /// `.toml` scenario file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenario: Option<String>,
    /// Deterministic seed for generated scenarios and simulation pacing.
    pub seed: u64,
    /// Whether `--seed` was explicitly specified by the caller (so a scenario's
    /// default `seed` does not override it).
    #[serde(default, skip_serializing_if = "is_false")]
    pub seed_explicit: bool,
    /// Optional host count override (`--hosts N`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hosts: Option<usize>,
    /// Optional total agent count override (`--agents N`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<usize>,
    /// Optional streaming words/tokens per second override (`--tps N`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tps: Option<u32>,
    pub clock: ClockMode,
    /// Hides the demo banner (keeps demo icon and isolation) for screenshots.
    pub bare: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            preset: Preset::default(),
            scenario: None,
            seed: DEFAULT_SEED,
            seed_explicit: false,
            hosts: None,
            agents: None,
            tps: None,
            clock: ClockMode::Auto,
            bare: false,
        }
    }
}

impl LaunchOptions {
    /// Words streamed per 500 ms tick for chats (`--tps` or preset default).
    pub fn words_per_tick(&self) -> usize {
        if let Some(tps) = self.tps {
            return (tps as usize / 2).max(1);
        }
        match self.preset {
            Preset::Stress => 60,
            _ => 9,
        }
    }
}

/// Snapshot of one demo core server's runtime metrics.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStats {
    pub host: String,
    pub terminals: usize,
    pub agents: usize,
    pub chats: usize,
    pub streams_in_flight: usize,
    pub ticks: u64,
    pub events_sent: u64,
    pub events_missed: u64,
}

/// Declarative TOML scenario file (`--scenario path.toml` or built-in name).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenarioFile {
    pub name: String,
    pub description: Option<String>,
    pub seed: Option<u64>,
    pub tps: Option<u32>,
    /// When true, primary checkout PRs show failing CI checks.
    pub failing_pr_checks: bool,
    pub hosts: Vec<HostSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSpec {
    pub name: String,
    #[serde(default)]
    pub projects: Vec<ProjectSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSpec {
    pub name: String,
    #[serde(default)]
    pub agents: Vec<AgentSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSpec {
    #[serde(default = "default_kind")]
    pub kind: String,
    pub task: String,
    #[serde(default = "default_state")]
    pub state: AgentState,
    #[serde(default)]
    pub chat: bool,
}

fn default_kind() -> String {
    "claude".to_owned()
}

fn default_state() -> AgentState {
    AgentState::Working
}

impl ScenarioFile {
    /// Validates every host and project name so no path component can escape
    /// the demo profile directory.
    pub fn validate(&self) -> Result<(), crate::Error> {
        if self.hosts.is_empty() {
            return Err(crate::Error::Scenario);
        }
        for host in &self.hosts {
            validate_safe_name(&host.name)?;
            for project in &host.projects {
                validate_safe_name(&project.name)?;
            }
        }
        Ok(())
    }

    /// Loads a built-in named scenario (`tour`, `pr-failing-checks`) or parses
    /// a `.toml` scenario file from disk.
    pub fn load(name_or_path: &str) -> Result<Option<Self>, crate::Error> {
        match name_or_path {
            "tour" => Ok(Some(builtin_tour())),
            "pr-failing-checks" => Ok(Some(builtin_pr_failing_checks())),
            "starter" | "team" | "warrior" | "stress" => Ok(None),
            other => {
                let path = Path::new(other);
                let text = std::fs::read_to_string(path)?;
                let parsed = Self::from_toml(&text)?;
                Ok(Some(parsed))
            }
        }
    }

    /// Parses TOML scenario text directly (used by tests and tooling).
    pub fn from_toml(text: &str) -> Result<Self, crate::Error> {
        let parsed: Self =
            toml::from_str(text).map_err(|err| crate::Error::ScenarioFile(err.to_string()))?;
        parsed.validate()?;
        Ok(parsed)
    }
}

fn builtin_tour() -> ScenarioFile {
    ScenarioFile {
        name: "tour".to_owned(),
        description: Some("Guided tour across chats, terminal agents, PRs, and alerts".to_owned()),
        seed: Some(42),
        tps: Some(24),
        failing_pr_checks: false,
        hosts: vec![
            HostSpec {
                name: "demo-studio".to_owned(),
                projects: vec![
                    ProjectSpec {
                        name: "acme-api".to_owned(),
                        agents: vec![
                            AgentSpec {
                                kind: "claude".to_owned(),
                                task: "Add rate-limit middleware and integration tests".to_owned(),
                                state: AgentState::Working,
                                chat: true,
                            },
                            AgentSpec {
                                kind: "codex".to_owned(),
                                task: "Audit retry budget saturation under load".to_owned(),
                                state: AgentState::Blocked,
                                chat: true,
                            },
                        ],
                    },
                    ProjectSpec {
                        name: "acme-web".to_owned(),
                        agents: vec![AgentSpec {
                            kind: "opencode".to_owned(),
                            task: "Polish live activity banner and dark contrast".to_owned(),
                            state: AgentState::Done,
                            chat: false,
                        }],
                    },
                ],
            },
            HostSpec {
                name: "build-box".to_owned(),
                projects: vec![ProjectSpec {
                    name: "ml-pipeline".to_owned(),
                    agents: vec![AgentSpec {
                        kind: "pi".to_owned(),
                        task: "Profile streaming eval sharding throughput".to_owned(),
                        state: AgentState::Working,
                        chat: false,
                    }],
                }],
            },
        ],
    }
}

fn builtin_pr_failing_checks() -> ScenarioFile {
    ScenarioFile {
        name: "pr-failing-checks".to_owned(),
        description: Some("Single host with a pull request whose CI checks failed".to_owned()),
        seed: Some(7),
        tps: Some(18),
        failing_pr_checks: true,
        hosts: vec![HostSpec {
            name: "demo-studio".to_owned(),
            projects: vec![ProjectSpec {
                name: "acme-api".to_owned(),
                agents: vec![AgentSpec {
                    kind: "claude".to_owned(),
                    task: "Diagnose failing burst_window check on PR #142".to_owned(),
                    state: AgentState::Blocked,
                    chat: true,
                }],
            }],
        }],
    }
}

/// Small deterministic SplitMix64 generator for seeded demo scenarios.
#[derive(Clone, Debug)]
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9e37_79b9_7f4a_7c15))
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(crate) fn index(&mut self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            (self.next_u64() as usize) % len
        }
    }
}
