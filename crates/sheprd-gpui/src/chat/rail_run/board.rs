//! Where a run's panel shows: the chat's own tab, or every chat of its
//! worktree.

use super::super::{
    pull_requests::{self, Error, Result},
    rail_cli,
};
use sheprd_chat_protocol::{RailPanel, worktree_rail};
use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    path::PathBuf,
};

enum Place {
    /// The chat listening here.
    Tab(PathBuf),
    /// The worktree `root`'s panels, kept under `base`.
    Worktree { base: PathBuf, root: PathBuf },
}

pub(super) struct Board {
    place: Place,
    /// Locked while a panel is read and written back, so checks running side
    /// by side keep each other's rows.
    lock: Option<PathBuf>,
}

impl Board {
    /// The chat `env` names, as [`sheprd_chat_protocol::AGENT_CHAT_ENV`] does.
    pub(super) fn chat(env: Option<&OsStr>) -> Result<Self> {
        let chat = pull_requests::address(env)?;
        Ok(Self {
            place: Place::Tab(chat),
            lock: worktree_rail::worktree_rail_dir().map(|dir| dir.with_file_name("rail-run.lock")),
        })
    }

    /// The worktree this process runs in.
    pub(super) fn worktree() -> Result<Self> {
        let base = worktree_rail::worktree_rail_dir().ok_or(Error::NoEndpointDir)?;
        Ok(Self::worktree_in(base, std::env::current_dir()?))
    }

    pub(super) fn worktree_in(base: PathBuf, cwd: PathBuf) -> Self {
        Self {
            lock: Some(base.with_file_name("rail-run.lock")),
            place: Place::Worktree {
                root: worktree_rail::resolve_worktree_root(&cwd),
                base,
            },
        }
    }

    /// Replaces the panel `id` with what `make` makes of it.
    pub(super) fn update(
        &self,
        id: &str,
        make: impl FnOnce(Option<&RailPanel>) -> RailPanel,
    ) -> Result<()> {
        let _lock = self.locked();
        match &self.place {
            Place::Tab(chat) => rail_cli::update(chat, id, make),
            Place::Worktree { base, root } => rail_cli::update_worktree_in(base, root, id, make),
        }
    }

    /// Without its lock, as before the directory is first made, the worst
    /// is a row another check's update drops until its next one.
    fn locked(&self) -> Option<File> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(self.lock.as_ref()?).ok()?;
        file.lock().ok()?;
        Some(file)
    }
}
