//! The pi extensions Sheprd's chats load, written where pi can read them. See
//! `extension/images.js` and `extension/mcp.js` for what they do.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const IMAGES_SOURCE: &str = include_str!("extension/images.js");
const IMAGES_NAME: &str = "sheprd-images.js";
const MCP_SOURCE: &str = include_str!("extension/mcp.js");
const MCP_NAME: &str = "sheprd-mcp.js";

/// Writes the image-pruning extension into Sheprd's private state directory and
/// returns its path, or `None` when there is none or it cannot be written: pi
/// then starts without it, as it did before.
pub(crate) fn install() -> Option<PathBuf> {
    let dir = sheprd_chat_protocol::endpoint_dir()?.join("pi");
    install_in(&dir).ok()
}

/// Writes the MCP-server extension into Sheprd's private state directory and
/// returns its path, or `None` when there is none or it cannot be written.
pub(crate) fn install_mcp() -> Option<PathBuf> {
    let dir = sheprd_chat_protocol::endpoint_dir()?.join("pi");
    install_mcp_in(&dir).ok()
}

/// Writes the image extension into `dir` unless it already holds this version.
fn install_in(dir: &Path) -> io::Result<PathBuf> {
    install_file(dir, IMAGES_NAME, IMAGES_SOURCE)
}

/// Writes the MCP extension into `dir` unless it already holds this version.
fn install_mcp_in(dir: &Path) -> io::Result<PathBuf> {
    install_file(dir, MCP_NAME, MCP_SOURCE)
}

fn install_file(dir: &Path, name: &str, source: &str) -> io::Result<PathBuf> {
    let path = dir.join(name);
    if fs::read(&path).is_ok_and(|held| held == source.as_bytes()) {
        return Ok(path);
    }
    fs::create_dir_all(dir)?;
    // A chat starting at the same time may write it too: each writes its
    // own file and renames it over, so pi never reads half of one.
    let partial = dir.join(format!(".{name}.{}", std::process::id()));
    let written = fs::write(&partial, source).and_then(|()| fs::rename(&partial, &path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written.map(|()| path)
}

#[cfg(test)]
mod tests;
