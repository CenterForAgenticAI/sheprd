//! What tells the daemon whether to start the app again. The app holds an
//! exclusive lock for as long as its process lives, windows or not, which
//! the system lets go of however it ends. Quitting on purpose leaves a mark
//! naming the current boot, so the app stays closed until it is opened again
//! or the computer restarts.

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

/// The lock in the app's state directory `dir`.
pub fn lock_path(dir: &Path) -> PathBuf {
    dir.join("app-running.lock")
}

/// The mark a quit leaves in the app's state directory `dir`.
pub fn quit_path(dir: &Path) -> PathBuf {
    dir.join("app-quit")
}

/// The app's hold on the lock; dropping it lets go.
#[derive(Debug)]
pub struct Running {
    _file: File,
}

impl Running {
    /// Takes the lock in `dir` and clears the last quit's mark. Blocks while
    /// an app that is still exiting holds it: call on a thread of its own.
    pub fn hold(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock_path(dir))?;
        file.lock()?;
        match fs::remove_file(quit_path(dir)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        Ok(Self { _file: file })
    }
}

/// This boot's name, or nothing where it cannot be read: a mark then lasts
/// until the app is opened again.
fn boot() -> String {
    sheprd_daemon::boot::current_boot_id()
        .map(String::from)
        .unwrap_or_default()
}

/// Leaves the mark of a quit the user asked for in `dir`.
pub fn note_quit(dir: &Path) -> io::Result<()> {
    fs::write(quit_path(dir), boot())
}

/// Whether the user quit the app since the computer started, by the mark at
/// `path`.
pub fn was_quit(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|mark| mark == boot())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_quit_lasts_until_the_app_opens_or_the_computer_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let mark = quit_path(dir.path());
        assert!(!was_quit(&mark), "never quit");
        note_quit(dir.path()).unwrap();
        assert!(was_quit(&mark));
        let running = Running::hold(dir.path()).unwrap();
        assert!(!was_quit(&mark), "opened again");
        assert!(crate::presence::app_posting(&lock_path(dir.path())));
        drop(running);
        assert!(!crate::presence::app_posting(&lock_path(dir.path())));
        fs::write(&mark, "another boot").unwrap();
        assert!(!was_quit(&mark), "the computer restarted");
    }
}
