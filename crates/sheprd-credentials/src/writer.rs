//! The confined secret writer the desktop card and the remote control
//! daemon share: a value goes into a workspace `.env` file (`env-file:`), a
//! whole `0600` file (`file:`), Sheprd's credential store (`keychain:`), or
//! the computer-scope environment file (`env`), and the caller gets back a
//! receipt naming the key, size, and place, never the value. Worktree
//! writes stay strictly inside the root (no `..`, no symlinks, exclusive
//! temporary file, fsync, rename). Every call blocks on files, the keyring,
//! or Git, so callers run it on a background worker.

mod confined;
mod destination;
mod env_file;
mod error;
mod git;
mod keychain;
mod secret;

pub use confined::ensure_private_dir;
pub use destination::{Destination, MAX_DESTINATION, parse_destination};
pub use error::Error;
pub use git::{Tracking, check_ignored};
pub use secret::{MAX_KEY, SecretValue, validate_key};

use crate::Store;
use confined::Place;
use std::path::Path;

/// Where each kind of destination lands on this host.
#[derive(Clone, Copy, Debug)]
pub struct Roots<'a> {
    /// The worktree `env-file:` and `file:` paths are under; `None` when
    /// the request has no workspace here.
    pub workspace: Option<&'a Path>,
    /// The private file store's directory, for `keychain:` with
    /// [`Store::File`].
    pub credentials: &'a Path,
    pub store: Store,
    /// The computer-scope environment file `env` upserts into; `None` where
    /// there is none, as on the desktop card.
    pub env: Option<&'a Path>,
}

/// What a write tells the chat and the agent: metadata only, never bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub key: String,
    pub summary: String,
}

/// Writes `secret` for `key` to `destination` under `roots`.
pub fn write(
    roots: &Roots<'_>,
    key: &str,
    destination: &Destination,
    secret: &SecretValue,
) -> Result<Receipt, Error> {
    validate_key(key)?;
    let bytes = secret.byte_len();
    let summary = match destination {
        Destination::EnvFile(relative) => {
            let root = roots.workspace.ok_or(Error::WorkspaceNotFound)?;
            env_file::upsert(&create(root, relative)?, key, secret.expose())?;
            format!(
                "Injected {key} ({bytes} bytes) into {} (mode 0600; redacted from chat)",
                relative.display()
            )
        }
        Destination::File(relative) => {
            let root = roots.workspace.ok_or(Error::WorkspaceNotFound)?;
            create(root, relative)?.replace(secret.expose().as_bytes())?;
            format!(
                "Wrote {key} ({bytes} bytes) to {} (mode 0600; redacted from chat)",
                relative.display()
            )
        }
        Destination::Keychain(service) => {
            keychain::save(roots.credentials, roots.store, service, key, Some(secret))?;
            format!(
                "Saved {key} ({bytes} bytes) to {} '{service}' (redacted from chat)",
                keychain::backend(roots.store)
            )
        }
        Destination::Env => {
            let (dir, name) = env_path(roots)?;
            ensure_private_dir(dir)?;
            env_file::upsert(&create(dir, name)?, key, secret.expose())?;
            format!("Saved {key} ({bytes} bytes) for agents started on this computer")
        }
    };
    Ok(Receipt {
        key: key.to_owned(),
        summary,
    })
}

/// Removes what a write of `key` to `destination` left: its line from an
/// env file, the whole `file:`, or the credential. False when nothing was
/// there to remove; a credential store does not say, so `keychain:` is
/// always true.
pub fn remove(roots: &Roots<'_>, key: &str, destination: &Destination) -> Result<bool, Error> {
    validate_key(key)?;
    match destination {
        Destination::EnvFile(relative) => {
            let root = roots.workspace.ok_or(Error::WorkspaceNotFound)?;
            remove_line(root, relative, key)
        }
        Destination::File(relative) => {
            let root = roots.workspace.ok_or(Error::WorkspaceNotFound)?;
            Place::open(root, relative, false)?.map_or(Ok(false), |place| place.remove())
        }
        Destination::Keychain(service) => {
            keychain::save(roots.credentials, roots.store, service, key, None)?;
            Ok(true)
        }
        Destination::Env => {
            let (dir, name) = env_path(roots)?;
            if !dir.exists() {
                return Ok(false);
            }
            remove_line(dir, name, key)
        }
    }
}

/// `relative` under `root`, its directories created.
fn create(root: &Path, relative: &Path) -> Result<Place, Error> {
    Place::open(root, relative, true)?.ok_or(Error::InvalidDestination)
}

fn remove_line(root: &Path, relative: &Path, key: &str) -> Result<bool, Error> {
    Place::open(root, relative, false)?.map_or(Ok(false), |place| env_file::remove(&place, key))
}

/// The computer-scope env file: its directory, and its name there.
fn env_path<'a>(roots: &Roots<'a>) -> Result<(&'a Path, &'a Path), Error> {
    let env = roots.env.ok_or(Error::InvalidDestination)?;
    let (Some(dir), Some(name)) = (env.parent(), env.file_name()) else {
        return Err(Error::InvalidDestination);
    };
    Ok((dir, Path::new(name)))
}

/// Whether `text`, a message sent into a chat, is the receipt [`write`]
/// made for `key` at `destination`: how a request answered elsewhere is
/// known to be answered.
pub fn is_receipt_for(text: &str, key: &str, destination: &Destination) -> bool {
    let (verb, place) = match destination {
        Destination::EnvFile(path) => ("Injected ", format!("into {} (mode ", path.display())),
        Destination::File(path) => ("Wrote ", format!("to {} (mode ", path.display())),
        Destination::Keychain(service) => ("Saved ", format!(" '{service}' (")),
        Destination::Env => ("Saved ", "for agents started on this computer".to_owned()),
    };
    let line = text.trim_start().lines().next().unwrap_or_default();
    line.strip_prefix(verb)
        .and_then(|rest| rest.strip_prefix(key))
        .and_then(|rest| rest.strip_prefix(" ("))
        .and_then(|rest| rest.split_once(" bytes) "))
        .is_some_and(|(count, written)| {
            !count.is_empty()
                && count.bytes().all(|b| b.is_ascii_digit())
                && match destination {
                    // After the store's name, which differs per computer.
                    Destination::Keychain(_) => written.contains(&place),
                    _ => written.starts_with(&place),
                }
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
