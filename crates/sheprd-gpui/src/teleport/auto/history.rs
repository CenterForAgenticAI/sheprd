//! The automatic moves made lately, so their limits hold across restarts.
//! Kept by this client alone, like Teleport's marks. Unlike those, a file
//! that cannot be read is not an empty one: it stops automatic moves.

use super::DAY;
use crate::{
    state_file::{self, Written},
    teleport::remote::RepoIdentity,
};
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Moves kept across every worktree; the oldest go first beyond this. Moves
/// older than a [`DAY`] count for nothing and go anyway.
const MAX_MOVES: usize = 512;
/// Bytes in one name. A worktree with a longer one never moves by itself.
const MAX_FIELD_BYTES: usize = 512;
/// JSON escapes a byte in at most six, plus names and punctuation.
const MAX_FILE_BYTES: u64 = (MAX_MOVES * (5 * 6 * MAX_FIELD_BYTES + 128) + 64) as u64;
const FILE: &str = "automatic-moves.json";

fn fits(field: &str) -> bool {
    !field.is_empty() && field.len() <= MAX_FIELD_BYTES
}

/// A worktree as every host knows it: by its repository's remote, or its
/// name, and its branch. Paths and workspace IDs differ from host to host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Worktree {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remote: Option<String>,
    repo: String,
    branch: String,
}

impl Worktree {
    /// `None` when it cannot be told apart later, as on a detached HEAD:
    /// such a worktree must not move by itself.
    pub(crate) fn new(repository: &RepoIdentity, branch: &str) -> Option<Self> {
        let remotes = &repository.remotes;
        let remote = remotes
            .iter()
            .find(|(name, _)| name == "origin")
            .or_else(|| remotes.first())
            .map(|(_, id)| id.as_str().to_owned());
        let worktree = Self {
            remote,
            repo: repository.name.clone(),
            branch: branch.to_owned(),
        };
        worktree.valid().then_some(worktree)
    }

    fn valid(&self) -> bool {
        self.remote.as_deref().is_none_or(fits) && fits(&self.repo) && fits(&self.branch)
    }

    /// Whether both are the same work. A shared name is enough, as a host
    /// may spell the remote its own way; taking two worktrees for one only
    /// makes both move less.
    pub(super) fn same(&self, other: &Self) -> bool {
        self.branch == other.branch
            && (self.repo == other.repo || (self.remote.is_some() && self.remote == other.remote))
    }
}

/// One automatic move, by endpoint ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Move {
    pub(crate) worktree: Worktree,
    pub(crate) from: String,
    pub(crate) to: String,
    /// Seconds since the Unix epoch.
    pub(crate) at: u64,
}

impl Move {
    fn valid(&self) -> bool {
        self.worktree.valid() && fits(&self.from) && fits(&self.to)
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    moves: Vec<Move>,
}

fn parse(bytes: &[u8]) -> crate::Result<Vec<Move>> {
    let saved: Saved = serde_json::from_slice(bytes)?;
    if saved.moves.len() > MAX_MOVES || !saved.moves.iter().all(Move::valid) {
        return Err(crate::dispatch::Error::InvalidHistory.into());
    }
    Ok(saved.moves)
}

/// The app's automatic moves, oldest first. The default one, which has no
/// file, is unavailable: fixtures and demos never move work.
#[derive(Default)]
pub(crate) struct History {
    moves: Vec<Move>,
    /// `None` when the file could not be read, so it is never overwritten,
    /// when no worker could start, and while quitting.
    writer: Option<state_file::Writer<Saved>>,
}

impl Global for History {}

impl History {
    /// Called before starting GPUI.
    pub(crate) fn load() -> Self {
        Self::at(crate::preferences::state_dir().map(|dir| dir.join(FILE)))
    }

    pub(super) fn at(path: Option<PathBuf>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        let opened = state_file::read(&path, MAX_FILE_BYTES)
            .and_then(|bytes| bytes.as_deref().map_or(Ok(Vec::new()), parse))
            .and_then(|moves| Ok((moves, state_file::Writer::start("automatic-moves", path)?)));
        match opened {
            Ok((moves, writer)) => Self {
                moves,
                writer: Some(writer),
            },
            Err(error) => {
                tracing::warn!(%error, "Automatic moves stay off: cannot open their history");
                Self::default()
            }
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let writer = cx.global_mut::<Self>().writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// The moves limits are kept by, or `None` when they cannot be: the file
    /// was unreadable, the last save failed, or this is a secondary app,
    /// which sees neither the primary's moves nor saves its own.
    pub(crate) fn moves(&self) -> Option<&[Move]> {
        let writer = self.writer.as_ref()?;
        (writer.written() != Written::Failed && !crate::instance::is_secondary())
            .then_some(self.moves.as_slice())
    }

    /// Remember `made`, before it starts. False when it cannot be, and then
    /// it must not start.
    #[must_use]
    pub(crate) fn record(&mut self, made: Move) -> bool {
        if self.moves().is_none() || !made.valid() {
            return false;
        }
        let Some(writer) = &self.writer else {
            return false;
        };
        let now = made.at;
        self.moves
            .retain(|old| now.saturating_sub(old.at) < DAY.as_secs());
        self.moves.push(made);
        let excess = self.moves.len().saturating_sub(MAX_MOVES);
        self.moves.drain(..excess);
        writer.save(Saved {
            moves: self.moves.clone(),
        });
        true
    }

    /// Write what was recorded and stop the writer, as quitting does.
    #[cfg(test)]
    pub(super) fn finish(&mut self) {
        if let Some(writer) = self.writer.take() {
            writer.finish();
        }
    }
}
