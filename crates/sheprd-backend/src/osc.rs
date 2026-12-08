//! Structured events reported in-band by terminal programs through standard
//! OSC escape sequences (OSC 7, OSC 9 / 9;4 / 777, OSC 133, OSC 7501, and
//! OSC 7577). Shared across `sheprd-terminal`, terminal backends, and the UI
//! so no layer defines mirror enums.

use crate::AgentStatus;
use std::path::PathBuf;

/// Execution state reported via OSC 7501 (Program Status Protocol).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramState {
    Blocked,
    Clear,
    Done,
    Error,
    Idle,
    Working,
}

impl ProgramState {
    /// Projects an OSC 7501 program state onto the app's sidebar `AgentStatus`.
    pub const fn to_agent_status(self) -> AgentStatus {
        match self {
            Self::Blocked | Self::Error => AgentStatus::Blocked,
            Self::Clear => AgentStatus::Unknown,
            Self::Done => AgentStatus::Done,
            Self::Idle => AgentStatus::Idle,
            Self::Working => AgentStatus::Working,
        }
    }
}

/// Reason a program is `blocked` under OSC 7501.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedKind {
    Auth,
    Permission,
    Question,
}

/// One OSC 7501 program status report, bounded and decoded.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProgramStatus {
    /// Stable ASCII program identifier (e.g. `claude-code`, `herdr-acp`).
    pub app: Option<String>,
    /// Hierarchical record path (e.g. `build/tests`), or `None` for the root record.
    pub id: Option<String>,
    /// Why the program is waiting on the user; only meaningful when `state == Blocked`.
    pub kind: Option<BlockedKind>,
    /// Detailed status message (decoded UTF-8, bounded).
    pub msg: Option<String>,
    /// Percentage 0..=100; only meaningful when `state` is `Working` or `Blocked`.
    pub progress: Option<u8>,
    pub state: ProgramState,
    /// Short human-readable title (decoded UTF-8, bounded).
    pub title: Option<String>,
}

/// Verified restart command registered via OSC 7577 (Program Resume Protocol).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResumeCommand {
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub pid: u32,
    pub time: u64,
}

/// One authenticated OSC 7577 report: either registers a restart command or
/// clears the previously registered command on graceful exit.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ResumeReport {
    Clear { pid: u32, time: u64 },
    Set(ResumeCommand),
}

/// Progress bar state from OSC 9;4 (ConEmu / Windows Terminal / Ghostty).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressState {
    Clear,
    Error,
    Indeterminate,
    Normal,
    Paused,
}

/// One OSC 9;4 progress update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TerminalProgress {
    pub state: ProgressState,
    /// Percentage 0..=100 when reported by `Normal`, `Error`, or `Paused`.
    pub value: Option<u8>,
}

/// One bounded desktop notification from OSC 9 or OSC 777.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalNotification {
    pub body: String,
    pub title: Option<String>,
}

/// Semantic shell prompt mark from OSC 133 (FinalTerm / Ghostty / WezTerm).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PromptMark {
    /// `OSC 133 ; A`: prompt started.
    PromptStart,
    /// `OSC 133 ; B`: prompt ended, user input started.
    CommandStart,
    /// `OSC 133 ; C`: command execution started.
    CommandExecuted,
    /// `OSC 133 ; D [; exit_code]`: command finished.
    CommandFinished { exit_code: Option<i32> },
}

/// Working directory path reported via OSC 7 (`file://host/path`).
pub type WorkingDirectory = PathBuf;
