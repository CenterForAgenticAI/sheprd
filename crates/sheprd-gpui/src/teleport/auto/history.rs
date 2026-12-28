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
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// Moves kept across every worktree; the oldest go first beyond this. Moves
/// older than a [`DAY`] count for nothing and go anyway.
const MAX_MOVES: usize = 512;
/// Bytes in one name. A worktree with a longer one never moves by itself.
const MAX_FIELD_BYTES: usize = 512;
/// Remotes kept of one repository, `origin` first. One beyond them can only
/// go unrecognised where the repository also has another name.
const MAX_REMOTES: usize = 8;
/// The names in a move: its remotes, repository and branch, and two hosts
/// with their machines.
const MAX_FIELDS: usize = MAX_REMOTES + 6;
/// JSON escapes a byte in at most six, plus names and punctuation.
const MAX_FILE_BYTES: u64 = (MAX_MOVES * (MAX_FIELDS * 6 * MAX_FIELD_BYTES + 256) + 64) as u64;
/// Between two tries to save what could not be saved.
const SAVE_AGAIN: Duration = Duration::from_secs(1);
const FILE: &str = "automatic-moves.json";

fn fits(field: &str) -> bool {
    !field.is_empty() && field.len() <= MAX_FIELD_BYTES
}

/// A worktree as every host knows it: by its repository's remotes, or its
/// name, and its branch. Paths and workspace IDs differ from host to host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedWorktree")]
pub(crate) struct Worktree {
    /// All of them, as Teleport finds a repository by any: in a fork, one
    /// host's `origin` is another's `upstream`.
    remotes: Vec<String>,
    repo: String,
    branch: String,
}

/// A saved [`Worktree`], also by an app that kept one remote.
#[derive(Deserialize)]
struct SavedWorktree {
    #[serde(default)]
    remote: Option<String>,
    #[serde(default)]
    remotes: Vec<String>,
    repo: String,
    branch: String,
}

impl From<SavedWorktree> for Worktree {
    fn from(saved: SavedWorktree) -> Self {
        let mut remotes = saved.remotes;
        if remotes.is_empty() {
            remotes.extend(saved.remote);
        }
        Self {
            remotes,
            repo: saved.repo,
            branch: saved.branch,
        }
    }
}

impl Worktree {
    /// `None` when it cannot be told apart later, as on a detached HEAD:
    /// such a worktree must not move by itself.
    pub(crate) fn new(repository: &RepoIdentity, branch: &str) -> Option<Self> {
        let (origin, others): (Vec<_>, Vec<_>) = repository
            .remotes
            .iter()
            .partition(|(name, _)| name == "origin");
        let mut remotes: Vec<String> = Vec::new();
        for (_, id) in origin.into_iter().chain(others) {
            if remotes.len() < MAX_REMOTES && !remotes.iter().any(|kept| kept == id.as_str()) {
                remotes.push(id.as_str().to_owned());
            }
        }
        let worktree = Self {
            remotes,
            repo: repository.name.clone(),
            branch: branch.to_owned(),
        };
        worktree.valid().then_some(worktree)
    }

    fn valid(&self) -> bool {
        self.remotes.len() <= MAX_REMOTES
            && self.remotes.iter().all(|remote| fits(remote))
            && fits(&self.repo)
            && fits(&self.branch)
    }

    /// Whether both are the same work. A shared name is enough, as a host
    /// may spell the remote its own way; taking two worktrees for one only
    /// makes both move less.
    pub(super) fn same(&self, other: &Self) -> bool {
        self.branch == other.branch
            && (self.repo == other.repo
                || self
                    .remotes
                    .iter()
                    .any(|remote| other.remotes.contains(remote)))
    }
}

/// One automatic move, by endpoint ID. It is one from the decision on,
/// whether or not it then reaches its host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Move {
    pub(crate) worktree: Worktree,
    pub(crate) from: String,
    pub(crate) to: String,
    /// The machines those were, which other endpoint IDs may name too.
    /// Absent in a file from before they were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) from_machine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) to_machine: Option<String>,
    /// Seconds since the Unix epoch.
    pub(crate) at: u64,
}

impl Move {
    fn valid(&self) -> bool {
        let machines = [&self.from_machine, &self.to_machine];
        self.worktree.valid()
            && fits(&self.from)
            && fits(&self.to)
            && machines.into_iter().flatten().all(|machine| fits(machine))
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
    /// When a failed save was last tried again.
    retried: Option<Instant>,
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
                retried: None,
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

    /// The moves limits are kept by, those not saved yet included, or `None`
    /// when they cannot be: the file was unreadable, or this is a secondary
    /// app, which sees neither the primary's moves nor saves its own. A
    /// failed save keeps no move from being decided, only from starting: see
    /// [`Self::saved`].
    pub(crate) fn moves(&self) -> Option<&[Move]> {
        self.writer.as_ref()?;
        (!crate::instance::is_secondary()).then_some(self.moves.as_slice())
    }

    /// Remember `made`, so that the next decision counts it. False when it
    /// cannot be. It must not start before [`Self::saved`] either.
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
        self.retried = None;
        true
    }

    /// Whether everything recorded is on disk, so that a restart keeps the
    /// limits. Never waits; tries a failed save again now and then.
    pub(crate) fn saved(&mut self, now: Instant) -> bool {
        let Some(writer) = &self.writer else {
            return false;
        };
        match writer.written() {
            Written::Saved => true,
            Written::Pending => false,
            Written::Failed => {
                let since = *self.retried.get_or_insert(now);
                if now.saturating_duration_since(since) >= SAVE_AGAIN {
                    self.retried = Some(now);
                    writer.save(Saved {
                        moves: self.moves.clone(),
                    });
                }
                false
            }
        }
    }

    /// Takes back `made`, which never started.
    pub(crate) fn withdraw(&mut self, made: &Move) {
        let Some(at) = self.moves.iter().rposition(|kept| kept == made) else {
            return;
        };
        self.moves.remove(at);
        if let Some(writer) = &self.writer {
            writer.save(Saved {
                moves: self.moves.clone(),
            });
        }
    }

    /// Waits for the disk, which test time is far ahead of.
    #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
    pub(super) fn settle(&self) {
        let until = Instant::now() + Duration::from_secs(30);
        while let Some(writer) = &self.writer
            && writer.written() == Written::Pending
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Write what was recorded and stop the writer, as quitting does.
    #[cfg(test)]
    pub(super) fn finish(&mut self) {
        if let Some(writer) = self.writer.take() {
            writer.finish();
        }
    }
}
