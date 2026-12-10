//! Library failures.
use std::{io, path::PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Library database failed: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("This item's file was purged or is no longer there")]
    Gone,
    #[error("Could not use {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("The other computer sent library data this Sheprd cannot read: {0}")]
    Malformed(#[from] serde_json::Error),
    #[error("The other computer sent a library item that is not valid")]
    InvalidItem,
    #[error(
        "The library is schema {found}; this Sheprd understands up to {known}. Update Sheprd to use it."
    )]
    NewerSchema { found: i64, known: i64 },
    #[error("No state directory is available for the library")]
    NoStateDirectory,
    #[error("That item is not in the library")]
    NotFound,
    #[error("This item's file is on {host}")]
    OnHost { host: String },
    #[error(transparent)]
    Private(#[from] sheprd_client::private_file::Error),
    #[error("The library answer is larger than {max} bytes")]
    TooLarge { max: usize },
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
