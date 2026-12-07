#![doc = include_str!("../README.md")]

mod backend;
pub mod client;
mod endpoint;
mod error;
pub mod ghostsnp;
pub mod tree;
pub mod wire;

pub use backend::{RexBackend, RexChanges, RexTerminal};
pub use client::{DEFAULT_CONTROL_TIMEOUT, RexControl, RexDataStream};
pub use endpoint::{Endpoint, SERVER_ENV};
pub use error::{Error, Result};
pub use ghostsnp::{SnapshotError, SnapshotHeader};
pub use tree::{
    LABEL_BLOCK, LABEL_FLAVOR, LABEL_SESSION, LABEL_WINDOW, ProjectedSession, ProjectedTab,
    RexAddress, TreeEvent, TreeState, flatten_terminals, project_sessions,
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
