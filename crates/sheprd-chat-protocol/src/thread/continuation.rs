//! One-shot, private launch data. The shell and process list see only a
//! fresh UUID. Never load a parent's thread file into a child's MCP tools.
pub mod excerpt;

use super::{Error, ThreadId};
use crate::{Agent, EntryId};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

pub const OPTION: &str = "--continuation";
pub const MAX_QUOTE: usize = 48 * 1024;

/// Provider IDs can be reused. A fresh continuation must only launch once.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Continuation {
    Resume(String),
    New(ThreadId),
}

impl Continuation {
    pub fn args(&self) -> [String; 2] {
        match self {
            Self::Resume(session) => ["--resume".into(), session.clone()],
            Self::New(id) => [OPTION.into(), id.to_string()],
        }
    }
}

/// Only the reference survives the launch. Names and pane ids can change.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Parent {
    pub thread: ThreadId,
    pub through: EntryId,
}

/// The native session and turn behind a completed Sheprd response.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CodexPoint {
    pub through: EntryId,
    pub session: uuid::Uuid,
    pub turn: uuid::Uuid,
}

#[derive(Deserialize, Serialize)]
pub struct Launch {
    #[serde(default)]
    pub fork: Option<CodexPoint>,
    pub agent: Agent,
    pub cwd: PathBuf,
    pub parent: Option<Parent>,
    pub quote: String,
}

// Leave generous time for shells starting on busy machines. A process
// exit loses the GUI timer, so the next launch also reaps abandoned files.
const MAX_AGE: Duration = Duration::from_secs(15 * 60);

fn expired(path: &Path, now: SystemTime) -> bool {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|meta| meta.is_file())
        .and_then(|meta| meta.modified().ok())
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age >= MAX_AGE)
}

fn sweep(dir: &Path, now: SystemTime) {
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    // Only touch our UUID-named files. Limit deletions per launch.
    for path in files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name();
            let id = name
                .to_str()?
                .strip_suffix(".continuation")?
                .parse::<ThreadId>()
                .ok()?;
            let path = Launch::path(dir, id);
            (path == file.path() && expired(&path, now)).then_some(path)
        })
        .take(32)
    {
        let _ = std::fs::remove_file(path);
    }
}

impl Launch {
    fn path(dir: &Path, id: ThreadId) -> PathBuf {
        dir.join(format!("{id}.continuation"))
    }

    pub fn write(&self, dir: &Path, id: ThreadId) -> Result<(), Error> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > super::MAX_RECORD_SIZE || self.quote.len() > MAX_QUOTE {
            return Err(Error::Size);
        }
        sweep(dir, SystemTime::now());
        crate::private::write(dir, &Self::path(dir, id), &bytes)?;
        Ok(())
    }

    pub fn take(dir: &Path, id: ThreadId) -> Result<Self, Error> {
        let path = Self::path(dir, id);
        if expired(&path, SystemTime::now()) {
            Self::discard(dir, id);
            return Err(
                std::io::Error::new(std::io::ErrorKind::NotFound, "continuation expired").into(),
            );
        }
        let bytes = crate::private::read_up_to(&path, super::MAX_RECORD_SIZE)?;
        std::fs::remove_file(path)?;
        if bytes.len() as u64 > super::MAX_RECORD_SIZE {
            return Err(Error::Size);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn discard(dir: &Path, id: ThreadId) {
        let _ = std::fs::remove_file(Self::path(dir, id));
    }
}

#[cfg(test)]
mod tests;
