//! Where a chat stands: the one reading of a transcript's status, its turn,
//! and what it asks of the person, that the reports to Herdr and every
//! indicator share.

use serde::{Deserialize, Serialize};

use super::{Status, Transcript};

/// What a chat is doing, or needs from the person. Sent to phones by name,
/// as a list row shows it.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    /// The agent is starting or its session is being created.
    #[default]
    Starting,
    /// Waiting for the next prompt.
    Idle,
    /// A prompt turn is running.
    Working,
    /// A permission request or question waits for an answer.
    Asking,
    /// The agent needs the person to sign in.
    SignIn,
    /// The session could not start, or the agent stopped answering.
    Failed,
    /// The agent process ended, with no sign-in left to do.
    Exited,
}

impl Standing {
    /// Whether nothing goes on until the person acts.
    pub fn needs_user(self) -> bool {
        matches!(self, Self::Asking | Self::Failed | Self::SignIn)
    }

    /// Whether a turn may be running: one that asks still holds what it
    /// took, such as file locks.
    pub fn in_turn(self) -> bool {
        matches!(self, Self::Asking | Self::Working)
    }
}

impl Transcript {
    /// When the latest turn ended: `None` when none has, or the program that
    /// ended it predates the time stamp, rather than an older turn's time.
    pub fn last_turn_ended_ms(&self) -> Option<u64> {
        self.entries
            .iter()
            .rev()
            .find_map(|entry| match &entry.kind {
                super::EntryKind::Turn(turn) => Some(turn.ended_ms),
                _ => None,
            })
            .flatten()
    }

    /// Where the chat stands. A running turn outweighs a sign-in prompt: the
    /// agent answers, so it has an account to answer with. The prompt outlasts
    /// the agent's process: many quit once refused for want of an account, and
    /// signing in is what starts them again, so one that exited signed out
    /// still waits on the person.
    pub fn standing(&self) -> Standing {
        if self.is_blocked() {
            return Standing::Asking;
        }
        match self.status {
            Status::Working => Standing::Working,
            _ if self.auth.is_some() => Standing::SignIn,
            Status::Starting => Standing::Starting,
            Status::Idle => Standing::Idle,
            Status::Failed { .. } => Standing::Failed,
            Status::Exited { .. } => Standing::Exited,
        }
    }
}
