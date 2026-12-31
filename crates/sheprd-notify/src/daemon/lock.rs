//! One daemon at a time: the running one holds an exclusive lock and writes
//! its process ID in it, which `status` reads.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a starting daemon waits out status checks: one second in all.
const STATUS_CHECK_RETRIES: u32 = 100;
const STATUS_CHECK_DELAY: Duration = Duration::from_millis(10);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("another sheprd-notify is running (process {pid})")]
    Running { pid: u32 },
}

/// The running daemon's lock; dropping it lets go.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

impl Lock {
    pub fn take(path: &Path) -> Result<Self, Error> {
        let io = |source| Error::Io {
            path: path.to_owned(),
            source,
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .map_err(io)?;
        let mut checks = 0;
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) => match running(path) {
                    // Only a daemon's lock is exclusive. A status check
                    // shares it for a moment, so wait for that to end.
                    None if checks < STATUS_CHECK_RETRIES => {
                        checks += 1;
                        std::thread::sleep(STATUS_CHECK_DELAY);
                    }
                    pid => {
                        return Err(Error::Running {
                            pid: pid.unwrap_or(0),
                        });
                    }
                },
                Err(TryLockError::Error(source)) => return Err(io(source)),
            }
        }
        file.set_len(0).map_err(io)?;
        write!(file, "{}", std::process::id()).map_err(io)?;
        Ok(Self { _file: file })
    }
}

/// The process ID of the daemon holding the lock at `path`, if one does.
pub fn running(path: &Path) -> Option<u32> {
    let file = OpenOptions::new().read(true).open(path).ok()?;
    match file.try_lock_shared() {
        Ok(()) => {
            let _ = file.unlock();
            None
        }
        Err(TryLockError::WouldBlock) => {
            // Windows keeps a locked file's bytes from other handles.
            Some(
                std::fs::read_to_string(path)
                    .ok()
                    .and_then(|text| text.trim().parse().ok())
                    .unwrap_or(0),
            )
        }
        Err(TryLockError::Error(_)) => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_second_daemon_stops_at_the_first_ones_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notify").join("daemon.lock");
        assert_eq!(running(&path), None);
        let lock = Lock::take(&path).unwrap();
        assert!(running(&path).is_some());
        assert!(matches!(Lock::take(&path), Err(Error::Running { .. })));
        drop(lock);
        assert_eq!(running(&path), None);
    }

    #[test]
    fn a_status_check_does_not_stop_a_starting_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.lock");
        let probe = File::create(&path).unwrap();
        probe.lock_shared().unwrap();
        let checking = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(probe);
        });
        let taken = Lock::take(&path);
        checking.join().unwrap();
        assert!(taken.is_ok(), "{taken:?}");
        assert!(running(&path).is_some());
    }
}
