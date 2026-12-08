//! Saved host-local agent and worktree labels on disk (`agent-labels.json`).

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// File name of the saved labels map inside the remote-control state directory.
pub const FILE: &str = "agent-labels.json";
/// Upper bound on the labels file read from disk.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum length of a checkout path encoded into a worktree label key.
const MAX_CWD_BYTES: usize = 4096;

/// Saved labels keyed by target identity (such as `worktree:{distro}:{cwd}`).
pub type Snapshot = BTreeMap<String, Vec<String>>;

/// Where the labels of the daemon whose state is `state_dir` are kept.
pub fn file(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE)
}

/// The key under which labels for a worktree checkout at `cwd` (and optional
/// WSL `distro`, empty for local) are stored.
pub fn worktree_key(distro: &str, cwd: &str) -> Option<String> {
    (!cwd.is_empty() && cwd.len() <= MAX_CWD_BYTES && !cwd.chars().any(char::is_control))
        .then(|| format!("worktree:{distro}:{cwd}"))
}

/// Reads the saved labels map from `state_dir`, returning an empty map if the
/// file is missing, oversized, or unreadable. Blocking.
pub fn load(state_dir: &Path) -> Snapshot {
    let path = file(state_dir);
    fs::File::open(path)
        .and_then(|reader| {
            if reader.metadata()?.len() > MAX_FILE_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "labels file too large",
                ));
            }
            Ok(serde_json::from_reader(io::BufReader::new(reader))?)
        })
        .unwrap_or_default()
}
