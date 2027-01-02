//! Agent-authored prompt provenance shared by the writer and rewind readers.
use crate::{
    Agent, MAX_BRIEFS, StartedWorktree,
    restore::MAX_SESSION_ID,
    thread::{Error, ThreadId},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The most a session's file may hold: [`MAX_BRIEFS`] short records and
/// [`MAX_WORKTREES`] paths and branches, escaped.
pub const MAX_FILE: u64 = 128 * 1024;
/// Worktrees kept for a session.
pub const MAX_WORKTREES: usize = 32;
/// A brief known by its text's checksum.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Known {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Agent>,
    #[serde(with = "hex")]
    pub sum: u64,
}

impl Known {
    pub fn of(text: &str, from: Option<Agent>) -> Self {
        Self {
            from,
            sum: checksum(text),
        }
    }
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct File {
    #[serde(default)]
    pub briefs: Vec<Known>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// The creator's thread, which finds it once it runs elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_thread: Option<ThreadId>,
    /// The short name of what the chat was started with, which its creator
    /// knows it by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// The worktrees its agent made, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktrees: Vec<StartedWorktree>,
}

/// The checksum a brief is known by: of its text as a client shows it,
/// without a paste envelope or surrounding blank space, so the prompt the
/// agent's log replays matches the one sent.
pub fn checksum(text: &str) -> u64 {
    let shown = crate::display::unwrap_paste(text).unwrap_or(text);
    stable_checksum(shown.trim())
}

/// FNV-1a: stable across Rust versions and machines, which a note read
/// back from a log written by an older run needs.
pub fn stable_checksum(body: &str) -> u64 {
    body.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The file of `session`, unless its id cannot name one safely.
pub fn path(dir: &Path, session: &str) -> Option<PathBuf> {
    let safe = !session.is_empty()
        && session.len() <= MAX_SESSION_ID
        && session
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    safe.then(|| dir.join(format!("{session}.json")))
}

/// A missing record is normal. A damaged one cannot establish authorship.
pub fn read(dir: &Path, session: &str) -> Result<File, Error> {
    let Some(path) = path(dir, session) else {
        return Ok(File::default());
    };
    let bytes = match crate::private::read_up_to(&path, MAX_FILE) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(File::default()),
        result => result?,
    };
    if bytes.len() as u64 > MAX_FILE {
        return Err(Error::Size);
    }
    let mut file: File = serde_json::from_slice(&bytes)?;
    file.briefs.truncate(MAX_BRIEFS);
    file.worktrees.truncate(MAX_WORKTREES);
    Ok(file)
}

/// A checksum as sixteen hex digits, as the notes write theirs.
mod hex {
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(sum: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{sum:016x}"))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        let text = String::deserialize(deserializer)?;
        u64::from_str_radix(&text, 16).map_err(serde::de::Error::custom)
    }
}
