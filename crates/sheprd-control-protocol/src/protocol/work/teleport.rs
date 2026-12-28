//! Automatic Teleport moves: an agent asks for its own worktree to go to a
//! less busy host, within what the person allowed in Settings.
use serde::{Deserialize, Serialize};

/// How long the app may take to read every host's load and the caller's
/// checkout before it answers a move that is not queued, or a dry run.
pub const DECIDE_WAIT_SECONDS: u64 = 40;

/// `teleport --to auto`, or `--to HOST` with `--yes`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoTeleport {
    /// The host to move to, by ID or label; absent, the app picks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Queue the move until every agent in the worktree is idle, and answer
    /// at once. Needs `yes`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub when_idle: bool,
    /// Move without the dialog, when the person allows automatic moves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yes: bool,
    /// Only say what would be decided now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
}

impl AutoTeleport {
    /// Whether the answer needs the hosts' load first.
    pub fn waits(&self) -> bool {
        self.dry_run || !self.when_idle
    }
}

/// What an automatic move would do now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeleportDecision {
    /// The label of the host the worktree is on.
    pub from: String,
    /// Where it would go; absent when it would stay.
    pub to: Option<String>,
    /// Why, for a person or an agent.
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeleportState {
    /// It waits for every agent in the worktree to be idle.
    Queued,
    /// Load is being read for the decision.
    Deciding,
    Moving,
    Moved,
    /// It was refused, cancelled, or failed: the work is where it was.
    Stayed,
}

/// The caller's worktree's automatic move, or the last one that ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeleportMove {
    pub worktree: String,
    pub from: String,
    /// Known once decided.
    pub to: Option<String>,
    pub state: TeleportState,
    /// The step under way, or how it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// How long a queued move still waits before it is dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in_seconds: Option<u64>,
}
