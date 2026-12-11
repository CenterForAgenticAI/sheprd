use std::{io, path::PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read the search's file {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the search's file is too long")]
    TooLong,
    #[error("the search's file is not valid")]
    Decode(#[source] serde_json::Error),
}
