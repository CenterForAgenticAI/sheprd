//! Progress an agent reports on its space, shown on the space's sidebar
//! row. The app keeps it in memory only; nothing reaches the daemon.
use serde::{Deserialize, Serialize};

/// Longest label the app shows, in characters; it cuts a longer one.
pub const MAX_LABEL: usize = 80;

/// How far the work in a space has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProgressState {
    /// Part of the work is done, in percent from 0 to 100.
    Running { percent: u8 },
    /// Work with no known end.
    Busy,
    /// The work finished. The app clears it after a few seconds.
    Done,
    /// The work stopped short, at `percent` when known.
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent: Option<u8>,
    },
}

impl ProgressState {
    /// The percent it carries, if any.
    pub fn percent(self) -> Option<u8> {
        match self {
            Self::Running { percent } => Some(percent),
            Self::Failed { percent } => percent,
            Self::Busy | Self::Done => None,
        }
    }
}

/// What an agent reports: the state, and an optional short label such as
/// `Running tests`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub state: ProgressState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The progress shown on the caller's space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressInfo {
    pub host: String,
    pub workspace: String,
    /// `None` once cleared, finished long enough ago, or never reported.
    pub progress: Option<Progress>,
}
