//! The desktop card's secret writes, through the confined writer the
//! remote control daemon shares (`sheprd_credentials::writer`): a value
//! goes into a workspace `.env` file (mode `0600`, exclusive temp file, no
//! symlinks, strictly inside the source workspace root) or Sheprd's system
//! credentials store, and only a receipt, never the bytes, reaches the
//! agent or the chat transcript. The card writes `env-file:` and
//! `keychain:` only; `file:` and `env` are the daemon's to answer.

use super::error::Error;
use sheprd_credentials::writer::{self, Roots};
pub(crate) use sheprd_credentials::writer::{
    Destination, Receipt as InjectionReceipt, SecretValue, validate_key,
};
use std::path::{Path, PathBuf};

/// Parses `env-file:<relative>` or `keychain:<name>`, the destinations
/// the desktop card writes.
pub(crate) fn parse_destination(raw: &str) -> Result<Destination, Error> {
    match writer::parse_destination(raw)? {
        destination @ (Destination::EnvFile(_) | Destination::Keychain(_)) => Ok(destination),
        Destination::File(_) | Destination::Env => {
            Err(writer::Error::InvalidDestination.into())
        }
    }
}

/// Injects `secret` for `key` into `destination`, confining `env-file:` writes
/// strictly to `workspace_root` and storing `keychain:` entries in Sheprd's
/// credential store (never inside the project workspace).
/// Must be called on a background thread (performs file/keyring I/O).
pub(crate) fn inject(
    workspace_root: Option<&Path>,
    key: &str,
    destination: &Destination,
    secret: &SecretValue,
) -> Result<InjectionReceipt, Error> {
    let credentials = default_credentials_dir();
    let roots = Roots {
        workspace: workspace_root,
        credentials: &credentials,
        store: sheprd_credentials::Store::for_policy(false),
        env: None,
    };
    Ok(writer::write(&roots, key, destination, secret)?)
}

fn default_credentials_dir() -> PathBuf {
    let config = crate::config::daemon_config_path(sheprd_client::local_var);
    config
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        .join("agent-vault")
}
