//! Control-socket operations handled only by the demo app: manual clock
//! ticking, forcing an agent's state, and reading demo runtime stats.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum DemoOp {
    /// Advance the demo simulation clock by `steps` ticks (default 1).
    Tick {
        #[serde(default = "one")]
        steps: u32,
    },
    /// Force agents matching `agent` (terminal address, app name, or `"all"`)
    /// into `state` (`working|blocked|done|idle|failed`).
    Set { agent: String, state: String },
    /// Read demo server metrics: hosts, terminals, agents, streams, ticks, and
    /// event counts.
    Stats,
}

fn one() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    Ticked {
        steps: u32,
        ticks: u64,
    },
    AgentSet {
        agent: String,
        state: String,
        matched: usize,
    },
    Stats(Box<DemoStats>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoStats {
    pub preset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario: Option<String>,
    pub clock: String,
    pub bare: bool,
    pub seed: u64,
    pub hosts: usize,
    pub terminals: usize,
    pub agents: usize,
    pub chats: usize,
    pub streams_in_flight: usize,
    pub ticks: u64,
    pub events_sent: u64,
    pub events_missed: u64,
    pub journal_entries: usize,
}
