//! `metrics`: what the devices' own remote control services recorded of
//! their agents and load, and the fleet's sums.

use serde::{Deserialize, Serialize};
pub use sheprd_client::link::ops::MetricsRange;

/// Why a connected device has no history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricsFault {
    /// Its Sheprd is older than this, or it has no such service.
    Outdated,
    /// Its remote control service never ran.
    Unrecorded,
    /// It is reached by a socket path, which may lead to any computer.
    Unidentified,
    Failed,
}

/// Agents per step, oldest first, each the most at once in it; None where
/// nothing was recorded. The seconds are summed over agents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentHistory {
    pub working: Vec<Option<u32>>,
    /// Agents that waited for the person.
    pub waiting: Vec<Option<u32>>,
    pub working_seconds: u64,
    pub waiting_seconds: u64,
}

impl AgentHistory {
    pub fn empty(steps: usize) -> Self {
        Self {
            working: vec![None; steps],
            waiting: vec![None; steps],
            ..Self::default()
        }
    }

    pub fn recorded(&self) -> bool {
        self.working.iter().any(Option::is_some)
    }

    /// The most working, or waiting, in one step.
    pub fn peak(&self) -> u32 {
        let seen = self.working.iter().chain(&self.waiting).flatten();
        seen.copied().max().unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostMetrics {
    pub id: String,
    pub host: String,
    pub online: bool,
    /// The host the sums count instead: the same machine, with a newer
    /// answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_as: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fault: Option<MetricsFault>,
    /// None until the host answered.
    pub agents: Option<AgentHistory>,
    /// Percent of all cores, and of memory, per step.
    pub cpu: Vec<Option<u8>>,
    pub memory: Vec<Option<u8>>,
}

/// The answer to `metrics`. Boxed in [`super::Reply`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetMetrics {
    pub range: MetricsRange,
    pub step_seconds: u64,
    /// When the last step ends, in seconds since the epoch.
    pub end: u64,
    /// Machines with a history, each counted once.
    pub machines: usize,
    pub total: AgentHistory,
    pub hosts: Vec<HostMetrics>,
}
