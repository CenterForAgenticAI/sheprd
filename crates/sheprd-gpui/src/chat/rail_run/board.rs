//! Where a run's panel shows: the chat's own tab, or every chat of its
//! worktree.

use super::super::{
    pull_requests::{self, Error, Result},
    rail_cli,
};
use sheprd_chat_protocol::{RailPanel, worktree_rail};
use std::{ffi::OsStr, path::PathBuf};

enum Place {
    /// The chat listening here.
    Tab(PathBuf),
    /// This worktree's panels.
    Worktree(PathBuf),
}

pub(super) struct Board {
    place: Place,
    /// Where worktrees' panels are kept, and the lock held while any panel
    /// is read and written back, so checks running side by side keep each
    /// other's rows.
    base: PathBuf,
}

impl Board {
    /// The chat `env` names, as [`sheprd_chat_protocol::AGENT_CHAT_ENV`] does.
    pub(super) fn chat(env: Option<&OsStr>) -> Result<Self> {
        Ok(Self {
            place: Place::Tab(pull_requests::address(env)?),
            base: worktree_rail::worktree_rail_dir().ok_or(Error::NoEndpointDir)?,
        })
    }

    /// The worktree this process runs in.
    pub(super) fn worktree() -> Result<Self> {
        let base = worktree_rail::worktree_rail_dir().ok_or(Error::NoEndpointDir)?;
        Ok(Self::worktree_in(base, std::env::current_dir()?))
    }

    pub(super) fn worktree_in(base: PathBuf, cwd: PathBuf) -> Self {
        Self {
            place: Place::Worktree(worktree_rail::resolve_worktree_root(&cwd)),
            base,
        }
    }

    /// Replaces the panel `id` with what `make` makes of it.
    pub(super) fn update(
        &self,
        id: &str,
        make: impl FnOnce(Option<&RailPanel>) -> RailPanel,
    ) -> Result<()> {
        let _lock = rail_cli::lock_updates_in(&self.base)?;
        match &self.place {
            Place::Tab(chat) => rail_cli::update(chat, id, make),
            Place::Worktree(root) => rail_cli::update_worktree_in(&self.base, root, id, make),
        }
    }
}
