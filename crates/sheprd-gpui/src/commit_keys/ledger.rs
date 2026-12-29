//! Where each copy of the key went, on disk before the copy is sent.

use super::plan::Entry;
use crate::state_file;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write as _},
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

const LIMIT: u64 = 4 * 1024 * 1024;

/// What is known of each computer, by id.
pub(super) type Ledger = BTreeMap<String, Entry>;

/// The ledger's file. Saves come from many tasks, so each carries its number
/// and an older one never replaces a newer.
pub(super) struct Book {
    file: PathBuf,
    written: Mutex<u64>,
}

impl Book {
    pub(super) fn new(file: PathBuf) -> Self {
        Self {
            file,
            written: Mutex::new(0),
        }
    }

    /// Blocking.
    pub(super) fn read(&self) -> crate::Result<Ledger> {
        Ok(match state_file::read(&self.file, LIMIT)? {
            Some(bytes) => serde_json::from_slice(&bytes)?,
            None => Ledger::new(),
        })
    }

    /// Returns once `ledger`, or a later one, would survive a crash or a
    /// power cut. Blocking.
    pub(super) fn write(&self, number: u64, ledger: &Ledger) -> crate::Result<()> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written >= number {
            return Ok(());
        }
        let folder = self
            .file
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut make = fs::DirBuilder::new();
        make.recursive(true);
        // As the key store beside it wants, whichever comes first.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        make.create(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(&serde_json::to_vec(ledger)?)?;
        file.as_file().sync_all()?;
        file.persist(&self.file).map_err(|error| error.error)?;
        // The rename itself, which Windows does not let a folder sync.
        #[cfg(unix)]
        fs::File::open(folder)?.sync_all()?;
        *written = number;
        Ok(())
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
