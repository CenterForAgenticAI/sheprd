//! Owner-only directories for the control sockets of the SSH masters this
//! crate starts: one per port forward, and the shared ones in `ssh::mux`.
use std::{
    fs::DirBuilder,
    io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// How many names already taken to pass over before giving up.
const MAX_TAKEN: usize = 256;

/// A fresh owner-only directory for one master's control socket, removed
/// with everything in it once dropped, which its owner does only after the
/// master is reaped. Creation fails rather than reuse anything already at
/// the path.
#[derive(Debug)]
pub(crate) struct ControlDir(PathBuf);

impl ControlDir {
    /// `prefix` names who made it; the process ID and a counter make it
    /// unique among running processes. A killed process leaves its
    /// directories behind, and a later one can get its ID, so names already
    /// taken are passed over.
    pub(crate) fn create(prefix: &str) -> io::Result<Self> {
        Self::create_in(&std::env::temp_dir(), prefix)
    }

    fn create_in(temp: &Path, prefix: &str) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut tries = 0;
        loop {
            let name = format!(
                "{prefix}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = Self::place(temp, &name);
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && tries < MAX_TAKEN => {
                    tries += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Where SSH binds the control socket.
    pub(crate) fn socket(&self) -> PathBuf {
        self.0.join("c")
    }

    /// Where to create the directory `name`: the temporary directory,
    /// unless the socket SSH binds there would not fit. SSH binds it under a
    /// 17-byte random suffix first, and Unix socket paths are limited to 104
    /// bytes on macOS (108 on Linux).
    pub(crate) fn place(temp: &Path, name: &str) -> PathBuf {
        let path = temp.join(name);
        if path.join("c").as_os_str().len() + 17 < 104 {
            path
        } else {
            Path::new("/tmp").join(name)
        }
    }
}

/// The `-o` value naming `socket` as a master's control socket. SSH expands
/// `%` tokens in a `ControlPath`, so a literal one is doubled.
pub(crate) fn control_path(socket: &Path) -> String {
    format!(
        "ControlPath={}",
        socket.to_string_lossy().replace('%', "%%")
    )
}

impl Drop for ControlDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Short enough that `place` keeps to it, however long `TMPDIR` is.
    fn short_temp() -> tempfile::TempDir {
        tempfile::tempdir_in("/tmp").unwrap()
    }

    #[test]
    fn a_directory_an_ended_process_left_is_passed_over_and_kept() {
        let temp = short_temp();
        let first = ControlDir::create_in(temp.path(), "mux").unwrap();
        let name = first.path().file_name().unwrap().to_str().unwrap();
        let (stem, number) = name.rsplit_once('-').unwrap();
        let number: u64 = number.parse().unwrap();
        // What a killed process that had this process's ID would leave.
        let left: Vec<PathBuf> = (number + 1..number + 9)
            .map(|number| temp.path().join(format!("{stem}-{number}")))
            .collect();
        for path in &left {
            std::fs::create_dir(path).unwrap();
        }

        let dir = ControlDir::create_in(temp.path(), "mux").unwrap();
        assert!(!left.iter().any(|path| path == dir.path()));
        drop(dir);
        assert!(left.iter().all(|path| path.is_dir()));
    }

    #[test]
    fn a_directory_that_cannot_be_made_is_an_error() {
        let temp = short_temp();
        let missing = temp.path().join("missing");
        let error = ControlDir::create_in(&missing, "mux").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
