//! `space rename`: the name asked for, and the answer.
use serde::{Deserialize, Serialize};

/// The longest label or mark one rename takes, in bytes.
pub const MAX_SPACE_LABEL: usize = 256;

/// How `space rename` changes the caller's space's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceNaming {
    /// Replace the name.
    Label(String),
    /// Put this before the name, unless it starts with it already.
    Prefix(String),
    /// Take this off the start of the name, when it is there.
    RemovePrefix(String),
}

impl SpaceNaming {
    /// The name a space called `current` gets, trimmed; empty when nothing
    /// is left. A mark matches without its outer spaces, which names lose.
    pub fn apply(&self, current: &str) -> String {
        match self {
            Self::Label(label) => label.trim().to_owned(),
            Self::Prefix(mark) if current.starts_with(mark.trim()) => current.to_owned(),
            Self::Prefix(mark) => format!("{mark}{current}").trim().to_owned(),
            Self::RemovePrefix(mark) => current
                .strip_prefix(mark.trim())
                .map_or(current, str::trim)
                .to_owned(),
        }
    }
}

/// The caller's space after `space rename`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceRenameInfo {
    pub workspace: String,
    pub label: String,
    /// Its name before; the same when nothing changed.
    pub previous: String,
}
