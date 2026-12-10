//! Why the confined writer refused or failed. The display text may reach a
//! person or an agent, so none of it carries the secret.

use std::{io, path::PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error(transparent)]
    Credentials(#[from] crate::Error),
    #[error("secret value cannot be empty")]
    EmptySecret,
    #[error("git check-ignore failed (exit code {code:?})")]
    GitFailed { code: Option<i32> },
    #[error("could not run git check-ignore")]
    GitSpawn(#[source] io::Error),
    #[error("git check-ignore did not answer in time")]
    GitTimeout,
    #[error(
        "secret destination is invalid: expected env-file:<relative-path>, file:<relative-path>, keychain:<name>, or env"
    )]
    InvalidDestination,
    #[error("secret key name is invalid: must match [A-Za-z_][A-Za-z0-9_]*")]
    InvalidKey,
    #[error("refusing to replace {path}, which is not a regular file")]
    NotFile { path: PathBuf },
    #[error("secret destination path must stay inside the workspace root")]
    PathEscapesRoot,
    #[error("secret value is too large (max {limit} bytes)")]
    SecretTooLarge { limit: usize },
    #[error("refusing to write secret through symlink {path}")]
    SymlinkRefused { path: PathBuf },
    #[error("cannot determine the source workspace for this secret request")]
    WorkspaceNotFound,
    #[error("failed to write secret to {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    // keep-sorted end
}
