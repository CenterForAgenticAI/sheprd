//! The fleet (`docs/relay-plan.md`, Fleet): what the daemon keeps of it,
//! and the window's Settings > Fleet page, where a person confirms every
//! change. Nothing is signed from the command line.
use serde::{Deserialize, Serialize};
use sheprd_remote_control::control::fleet::View;

/// Asking the daemon takes up to its own answer timeout.
const DAEMON_WAIT_SECONDS: u64 = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum FleetOp {
    /// The fleet as this computer's daemon keeps it: members and hosts.
    Status,
    /// Shows Settings > Fleet, where computers are invited and hosts shared.
    Open,
    /// Shows Settings > Fleet asking why to remove a member, named by its
    /// ID or name; the user confirms there.
    Remove { member: String },
    /// Shows Settings > Fleet asking to remove a host everywhere, by its ID
    /// or name; the user confirms there.
    RemoveHost { host: String },
    /// Shows Settings > Fleet asking to remove every way a fleet reaches a
    /// machine this Sheprd connects to, by its device ID or name; the user
    /// confirms there.
    Scrub { machine: String },
    /// Shows Settings > Fleet asking to invite a computer this Sheprd
    /// reaches that is in no fleet, by its device ID or name, or, with
    /// none named, offering to invite all of them; the user confirms there.
    Invite {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    /// Shows Settings > Fleet offering to join the fleet a computer this
    /// Sheprd reaches is a member of, while this computer is in none,
    /// optionally named by its device ID or name; the user confirms there.
    Join {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    /// Opens the confirmation that updates Sheprd across the fleet (every
    /// reachable fleet computer and Sheprd host, plus this computer); the
    /// user confirms there.
    Update,
}

impl FleetOp {
    pub fn wait_seconds(&self) -> u64 {
        match self {
            // A removal or fleet update reads the daemon's view first.
            Self::Status | Self::Remove { .. } | Self::RemoveHost { .. } | Self::Update => {
                DAEMON_WAIT_SECONDS
            }
            Self::Open | Self::Scrub { .. } | Self::Invite { .. } | Self::Join { .. } => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    Status {
        /// What the daemon keeps, when this computer is in a fleet.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<Box<View>>,
        /// Why the daemon did not answer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// `fleet update`: the fleet machines the open confirmation will update,
    /// and any skipped (offline, disabled, updating, etc.) with why.
    Update {
        targets: Vec<super::hosts::UpdateTarget>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skipped: Vec<super::hosts::UpdateSkipped>,
    },
}

#[cfg(test)]
mod tests;
