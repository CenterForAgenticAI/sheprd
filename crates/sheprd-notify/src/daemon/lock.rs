//! One daemon at a time: the running one holds an exclusive lock and writes
//! its process ID in it, which `status` reads.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io::Write,
    path::{Path, PathBuf},
};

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
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(Error::Running {
                    pid: running(path).unwrap_or(0),
                });
            }
            Err(TryLockError::Error(source)) => return Err(io(source)),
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
}
