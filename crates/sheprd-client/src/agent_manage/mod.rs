//! Shared host-side ACP coding agent discovery, installation, passive auth
//! checks, and headless sign-in (`AuthRunner`).
//!
//! Shared by `sheprd-acp` (in-chat auth), `sheprd-remote-control` (remote
//! `/api/v2/agents` API for phones and desktops), and `sheprd-gpui` (Settings >
//! Agents on local and SSH/remote hosts).

pub mod auth;
mod error;
pub mod install;
pub mod update;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

pub use error::{Error, Result};

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use moonkit_host::{Environment, Policy};

fn environment(path: Option<&OsStr>, home: Option<&Path>) -> Environment {
    Environment {
        path: path.map(OsStr::to_owned),
        home: home.map(Path::to_owned),
        local_app_data: if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        } else {
            None
        },
    }
}

/// Inherited PATH first, then user installations and package managers.
pub fn search_path(path: Option<&OsStr>, home: Option<&Path>) -> OsString {
    environment(path, home)
        .search(Policy::SheprdClient)
        .join()
        .unwrap_or_default()
}

/// Search only the supplied PATH, including extensionless Windows shims last.
pub fn find_program(program: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    environment(path, None)
        .exact(Policy::SheprdClient)
        .find(program)
}
