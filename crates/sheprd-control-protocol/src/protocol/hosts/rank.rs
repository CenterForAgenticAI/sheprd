//! The hosts the caller's worktree could move to, by the room each has.
use serde::{Deserialize, Serialize};

/// Whether a host has the repository already, as far as the app can see.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryState {
    Present,
    /// Connected without it: it would be cloned there first.
    Missing,
    /// Not known until the host is asked.
    #[default]
    Unknown,
}

/// Why Teleport cannot take the caller's work to a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeleportBlock {
    /// The work is on this host already.
    OwnHost,
    /// This computer's system cannot run Teleport.
    Unsupported,
    /// The caller's workspace is not a linked Git worktree.
    NotLinkedWorktree,
    /// Teleport cannot run scripts on the host the work is on.
    SourceNotScriptable,
    /// The window is moving other work.
    Moving,
    Paused,
    /// Teleport cannot run scripts on this host.
    NotScriptable,
    /// The host the work is on, or one listed before, under another name.
    SameMachine,
    Offline,
}

/// One host and the room it has for one more worktree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RankedHost {
    pub id: String,
    pub label: String,
    /// The host the caller's worktree is on.
    pub own: bool,
    pub online: bool,
    pub paused: bool,
    /// Whether the load below was read. When false the load and the score
    /// are absent, which says nothing about how busy the host is.
    pub sampled: bool,
    /// Why the host's load could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_error: Option<String>,
    /// Room in cores, as Smart Dispatch scores it: more is better.
    pub score: Option<f32>,
    pub spare_cores: Option<f32>,
    /// Share of all cores busy, 0 to 100.
    pub cpu_percent: Option<f32>,
    pub cores: Option<u32>,
    /// The 5 minute load average, where the OS keeps one.
    pub load5: Option<f32>,
    /// Share of memory in use, 0 to 100.
    pub memory_percent: Option<f32>,
    /// Agents working there now.
    pub working_agents: u32,
    pub repository: RepositoryState,
    /// Whether Teleport could take the caller's work there.
    pub teleport: bool,
    /// Why not, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teleport_block: Option<TeleportBlock>,
}

/// The answer to `host rank`. Boxed in [`super::Reply`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostRank {
    /// The label of the host the caller's worktree is on.
    pub host: String,
    /// The caller's repository; absent outside a Git checkout.
    pub repository: Option<String>,
    pub branch: Option<String>,
    /// Best first: hosts whose load was read by score, then online ones
    /// not sampled yet, then those offline or paused.
    pub hosts: Vec<RankedHost>,
}
