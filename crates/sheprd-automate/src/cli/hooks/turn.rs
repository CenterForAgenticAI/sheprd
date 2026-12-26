//! One command at a time changes the webhooks. A command writes the store,
//! tells GitHub, then writes the store again; two at once could leave GitHub
//! with the token of one and the store with the other's, recorded as current.

use crate::{
    Error, Result,
    paths::{Paths, private_dir, private_file},
};
use std::{
    fs::{File, TryLockError},
    thread,
    time::{Duration, Instant},
};

/// How long a command waits for the one before it: as long as one `gh` call
/// may take.
pub(in crate::cli) const WAIT: Duration = super::github::GH_TIMEOUT;
const POLL: Duration = Duration::from_millis(50);

/// The turn to change webhooks, on every process of this computer; given up
/// on drop.
pub(in crate::cli) struct Turn {
    _file: File,
}

impl Turn {
    pub(in crate::cli) fn take(paths: &Paths, wait: Duration) -> Result<Self> {
        let path = paths.hooks_lock();
        private_dir(&paths.state).map_err(Error::io(&paths.state))?;
        let file = private_file()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(Error::io(&path))?;
        let deadline = Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => thread::sleep(POLL),
                Err(TryLockError::WouldBlock) => {
                    return Err(Error::Webhooks(
                        "another command is still changing this computer's webhooks; nothing changed, try again once it ends".into(),
                    ));
                }
                Err(TryLockError::Error(error)) => {
                    return Err(Error::io(&path)(error));
                }
            }
        }
    }
}
