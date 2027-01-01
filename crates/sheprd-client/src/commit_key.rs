//! What a computer says of the key a person's agents sign commits with
//! (`docs/remote-signing-plan.md`, A key of the agents' own): its public
//! half, and what protects the private one. The key itself is kept and used
//! by `sheprd_remote_control::control::commit_key` alone.

use crate::{link::ops::CommitKeyHeld, private_file};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The record's file, in a folder for this user only.
pub const RECORD: &str = "agent.json";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("could not read the record of the agents' signing key")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Private(#[from] private_file::Error),
    #[error("the saved record of the signing key cannot be read")]
    Record(#[from] serde_json::Error),
    // keep-sorted end
}

/// The keys of the paired devices that sign for this computer, there only
/// while one does.
pub const DEVICES: &str = "keys.json";

/// Whether a paired device signs for the computer whose folder is `dir`.
pub fn phone_signs(dir: &Path) -> bool {
    dir.join(DEVICES).is_file()
}

/// Where this computer's agents find it, beside the devices that sign.
pub fn dir() -> Option<PathBuf> {
    Some(
        crate::local_path::state_dir()?
            .join("remote")
            .join("signing"),
    )
}

/// What `dir` says; `None` when it was never offered a key. Blocking.
pub fn held(dir: &Path) -> Result<Option<CommitKeyHeld>, Error> {
    let file = dir.join(RECORD);
    if !private_file::check_existing(&file)? {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&fs::read(file)?)?))
}
