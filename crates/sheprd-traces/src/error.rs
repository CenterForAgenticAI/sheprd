//! Traces failures.
use std::{io, path::PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Traces database failed: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("Day journal failed at {}: {source}", path.display())]
    DayJournal {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Traces is disabled in settings")]
    Disabled,
    #[error("Could not read {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(
        "This traces index is schema {found}; this build understands up to {known}. Update Sheprd to use it."
    )]
    NewerSchema { found: i64, known: i64 },
    #[error("No state directory is available for traces")]
    NoStateDirectory,
    #[error(transparent)]
    Path(#[from] sheprd_client::local_path::PathError),
    #[error(transparent)]
    Private(#[from] sheprd_client::private_file::Error),
    #[error("Traces replication is disabled in settings")]
    ReplicationDisabled,
    #[error("Could not read Traces settings from {}: {source}", path.display())]
    Settings {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },
    #[error("Saved parser state is not valid: {0}")]
    State(#[source] serde_json::Error),
    #[error(transparent)]
    Sync(#[from] crate::sync::Error),
    #[error("Could not watch session files: {0}")]
    Watch(#[from] notify::Error),
    #[error("Traces writer stopped before completing the write")]
    WriterStopped,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    /// Whether another connection held the index for longer than this one
    /// waits, as rebuilding a large one can. The same call can work later.
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Database(error) if crate::store::is_busy(error))
    }
}
