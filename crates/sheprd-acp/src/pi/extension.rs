//! The pi extension Sheprd's chats load, written where pi can read it. See
//! `extension/images.js` for what it does.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const SOURCE: &str = include_str!("extension/images.js");
const NAME: &str = "sheprd-images.js";

/// Writes the extension into Sheprd's private state directory and returns
/// its path, or `None` when there is none or it cannot be written: pi then
/// starts without it, as it did before.
pub(crate) fn install() -> Option<PathBuf> {
    let dir = sheprd_chat_protocol::endpoint_dir()?.join("pi");
    install_in(&dir).ok()
}

/// Writes the extension into `dir` unless it already holds this version.
fn install_in(dir: &Path) -> io::Result<PathBuf> {
    let path = dir.join(NAME);
    if fs::read(&path).is_ok_and(|held| held == SOURCE.as_bytes()) {
        return Ok(path);
    }
    fs::create_dir_all(dir)?;
    // A chat starting at the same time may write it too: each writes its
    // own file and renames it over, so pi never reads half of one.
    let partial = dir.join(format!(".{NAME}.{}", std::process::id()));
    let written = fs::write(&partial, SOURCE).and_then(|()| fs::rename(&partial, &path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written.map(|()| path)
}

#[cfg(test)]
mod tests;
