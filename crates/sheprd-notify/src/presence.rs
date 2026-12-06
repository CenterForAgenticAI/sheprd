//! Whether the app is posting. The app holds an exclusive lock on a file in
//! its state directory from once it hears its agents until it exits, and the
//! system lets go of it when the app crashes, so it never goes stale. The
//! daemon looks just before each post and stays quiet while the lock is
//! held: one poster at a time, and no banner twice.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io,
    path::{Path, PathBuf},
};

/// The lock's file name in the app's state directory.
pub const FILE: &str = "notifications-app.lock";

/// The lock in the state directory `dir`.
pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// The app's hold on the lock; dropping it lets go.
#[derive(Debug)]
pub struct Posting {
    _file: File,
}

impl Posting {
    /// Takes the lock at `path`. `None` when another app process holds it,
    /// as a second instance's does: the first keeps posting.
    pub fn take(path: &Path) -> io::Result<Option<Self>> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

/// Whether an app process holds the lock at `path` now. A lock that cannot
/// be checked counts as held, so a broken check never posts twice.
pub fn app_posting(path: &Path) -> bool {
    let file = match OpenOptions::new().read(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return false,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "Cannot check whether Sheprd runs");
            return true;
        }
    };
    match file.try_lock_shared() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(error)) => {
            tracing::warn!(path = %path.display(), %error, "Cannot check whether Sheprd runs");
            true
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_daemon_sees_the_app_only_while_it_holds_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let lock = path(dir.path());
        assert!(!app_posting(&lock), "never started");
        let held = Posting::take(&lock).unwrap().unwrap();
        assert!(app_posting(&lock));
        // A second app instance leaves the posting to the first.
        assert!(Posting::take(&lock).unwrap().is_none());
        drop(held);
        assert!(!app_posting(&lock), "quit or crashed");
        assert!(Posting::take(&lock).unwrap().is_some());
    }
}
