//! Where the daemon reads and keeps things: the app's own state and config
//! directories, which it shares with the app, and a folder of its own in
//! the state directory.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no state directory: neither XDG_STATE_HOME nor a home directory is set")]
    NoStateDir,
    #[error("no configuration directory: {0}")]
    NoConfigDir(String),
}

/// The app's directories, as the app resolves them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// The app's state directory: mutes, saved tabs, the posting lock.
    pub state: PathBuf,
    /// Sheprd's configuration directory.
    pub config: PathBuf,
}

impl Paths {
    pub fn current() -> Result<Self, Error> {
        let state = sheprd_client::local_path::state_dir().ok_or(Error::NoStateDir)?;
        let config = sheprd_client::local_path::config_root()
            .map_err(|error| Error::NoConfigDir(error.to_string()))?
            .join(sheprd_client::local_path::CONFIG_DIR_NAME);
        Ok(Self { state, config })
    }

    /// The daemon's own folder.
    pub fn own(&self) -> PathBuf {
        self.state.join("notify")
    }

    /// The lock one running daemon holds.
    pub fn daemon_lock(&self) -> PathBuf {
        self.own().join("daemon.lock")
    }

    /// What the service writes its output to.
    pub fn log(&self) -> PathBuf {
        self.own().join("daemon.log")
    }

    /// What the daemon last did, for `status`.
    pub fn report(&self) -> PathBuf {
        self.own().join("status.json")
    }

    pub fn app_lock(&self) -> PathBuf {
        sheprd_notify::presence::path(&self.state)
    }

    pub fn running_lock(&self) -> PathBuf {
        sheprd_notify::keep::lock_path(&self.state)
    }

    pub fn quit_mark(&self) -> PathBuf {
        sheprd_notify::keep::quit_path(&self.state)
    }

    pub fn mutes(&self) -> PathBuf {
        self.state.join(sheprd_notify::mutes::FILE)
    }

    pub fn saved_tabs(&self) -> PathBuf {
        self.state.join("browser-tabs.json")
    }
}
