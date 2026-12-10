//! What the last workspace a phone made here was made with, on disk
//! (`control::recent_workspace`).

use std::path::{Path, PathBuf};

/// Where the daemon whose state is `state_dir` keeps it.
pub fn file(state_dir: &Path) -> PathBuf {
    state_dir.join("recent_workspace.json")
}
