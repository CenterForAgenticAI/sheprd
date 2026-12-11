//! Where a secret goes, parsed from `env-file:REL`, `file:REL`,
//! `keychain:NAME`, or `env`.

use super::Error;
use std::{
    fmt,
    path::{Component, Path, PathBuf},
};

/// The longest destination accepted, in bytes.
pub const MAX_DESTINATION: usize = 256;

/// A validated destination for a secret.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    /// `KEY=value` upserted into a `0600` dotenv file under the workspace.
    EnvFile(PathBuf),
    /// The whole value as a `0600` file under the workspace.
    File(PathBuf),
    /// The host's credential store, under this service name.
    Keychain(String),
    /// The computer-scope environment file of the daemon.
    Env,
}

impl Destination {
    /// The path under the workspace root, for the destinations that need one.
    pub fn relative(&self) -> Option<&Path> {
        match self {
            Self::EnvFile(path) | Self::File(path) => Some(path),
            Self::Keychain(_) | Self::Env => None,
        }
    }

    /// Whether it is written inside a workspace's worktree.
    pub fn in_workspace(&self) -> bool {
        self.relative().is_some()
    }
}

/// The canonical form, which [`parse_destination`] reads back to the same
/// value.
impl fmt::Display for Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EnvFile(path) => write!(f, "env-file:{}", slashed(path)),
            Self::File(path) => write!(f, "file:{}", slashed(path)),
            Self::Keychain(name) => write!(f, "keychain:{name}"),
            Self::Env => f.write_str("env"),
        }
    }
}

/// `path`'s normal components joined by `/`, whatever the platform.
fn slashed(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Parses `env-file:<relative>`, `file:<relative>`, `keychain:<name>`, or
/// `env`. A path that is absolute or climbs out of the root is
/// [`Error::PathEscapesRoot`].
pub fn parse_destination(raw: &str) -> Result<Destination, Error> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_DESTINATION {
        return Err(Error::InvalidDestination);
    }
    if trimmed == "env" {
        return Ok(Destination::Env);
    }
    if let Some(rel) = trimmed.strip_prefix("env-file:") {
        return relative(rel).map(Destination::EnvFile);
    }
    if let Some(rel) = trimmed.strip_prefix("file:") {
        return relative(rel).map(Destination::File);
    }
    if let Some(name) = trimmed.strip_prefix("keychain:") {
        let name = name.trim();
        if name.is_empty()
            || name.len() > 128
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(Error::InvalidDestination);
        }
        return Ok(Destination::Keychain(name.to_owned()));
    }
    Err(Error::InvalidDestination)
}

/// A path that stays under its root: not absolute, no `..`, and at least
/// one name.
fn relative(rel: &str) -> Result<PathBuf, Error> {
    let rel = rel.trim();
    if rel.is_empty() || rel.contains('\0') {
        return Err(Error::InvalidDestination);
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(Error::PathEscapesRoot);
    }
    let path = PathBuf::from(rel);
    if path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::PathEscapesRoot);
    }
    if !path.components().any(|c| matches!(c, Component::Normal(_))) {
        return Err(Error::InvalidDestination);
    }
    Ok(path)
}
