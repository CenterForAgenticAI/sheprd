//! The providers' saved secrets, in Sheprd's credential store beside the
//! GUI config, under each provider's own plaintext opt-in.

use crate::{Error, Result};
use secrecy::SecretString;
pub use sheprd_credentials::Store;
use std::path::PathBuf;

pub type Entry = sheprd_credentials::Entry<Error>;

/// The directory the GUI config, and so the private credential files, live in.
fn directory(entry: &Entry) -> Result<PathBuf> {
    Ok(sheprd_client::config_migration::prepare_credential_dir(
        entry.file.to_str().ok(),
    )?)
}

/// Read `entry` from `store`. Callers run on a background worker.
pub fn read_entry(store: Store, entry: &Entry) -> Result<Option<SecretString>> {
    sheprd_credentials::read_entry(store, entry, &directory(entry)?)
}

/// Write or remove `entry` in `store`. Callers run on a background worker.
pub fn save_entry(store: Store, entry: &Entry, token: Option<&SecretString>) -> Result<()> {
    sheprd_credentials::save_entry(store, entry, &directory(entry)?, token)
}
