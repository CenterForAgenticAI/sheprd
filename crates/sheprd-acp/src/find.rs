//! The file a finder chat is started with (`--find-file`): what a client
//! already knows about the person's spaces and chats, and their search.

mod error;

pub use error::Error;

use sheprd_chat_protocol::find::{Find, MAX_FILE};
use std::{fs, io::Read as _, path::Path};

/// Reads what is at `path` and removes the file, which was written for this
/// chat alone.
pub(crate) fn take(path: &Path) -> Result<Find, Error> {
    let read = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    let opened = fs::File::open(path).map_err(read)?;
    let _ = fs::remove_file(path);
    let mut bytes = Vec::new();
    opened
        .take(MAX_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(read)?;
    if bytes.len() > MAX_FILE {
        return Err(Error::TooLong);
    }
    let find: Find = serde_json::from_slice(&bytes).map_err(Error::Decode)?;
    if !find.is_valid() {
        return Err(Error::TooLong);
    }
    Ok(find)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
