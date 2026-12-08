//! Loading the customizable space-naming prompt template from
//! `~/.config/sheprd/chat-prompts/space-name.md`, falling back to the
//! built-in [`sheprd_chat_protocol::naming::SPACE_PROMPT`].
//!
//! Blocking: read only on a worker thread, never on the UI thread.

use sheprd_chat_protocol::naming::{SPACE_PROMPT, SPACE_PROMPT_FILE};
use std::{
    io::{self, Read as _},
    path::{Path, PathBuf},
};

/// The longest prompt file read, in bytes, matching `sheprd-acp`'s chat prompts.
pub(super) const MAX_FILE: u64 = 16 * 1024;
/// The folder user prompt templates live in, under the configuration root.
const DIR: &str = "sheprd/chat-prompts";

/// The user's `chat-prompts` folder on this machine, migrating any legacy
/// `herdr/chat-prompts` directory first.
fn dir() -> Option<PathBuf> {
    let dir = sheprd_client::local_path::config_root().ok()?.join(DIR);
    sheprd_client::config_migration::migrate_chat_prompts(&dir);
    Some(dir)
}

/// Loads the space-naming prompt template from disk when the user has a
/// non-empty copy in `~/.config/sheprd/chat-prompts/space-name.md`, otherwise
/// returns [`SPACE_PROMPT`].
pub(super) fn load() -> String {
    match dir() {
        Some(dir) => load_from(&dir),
        None => SPACE_PROMPT.to_owned(),
    }
}

/// [`load`] reading from `dir`, migrating a legacy sibling `herdr/chat-prompts`
/// directory first when `dir` is `<root>/sheprd/chat-prompts`.
pub(super) fn load_from(dir: &Path) -> String {
    sheprd_client::config_migration::migrate_chat_prompts(dir);
    let path = dir.join(SPACE_PROMPT_FILE);
    read_override(&path).unwrap_or_else(|| SPACE_PROMPT.to_owned())
}

fn read_override(path: &Path) -> Option<String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "Ignoring unreadable space naming prompt");
            return None;
        }
    };
    let mut bytes = Vec::new();
    if let Err(error) = file.take(MAX_FILE + 1).read_to_end(&mut bytes) {
        tracing::warn!(path = %path.display(), %error, "Ignoring unreadable space naming prompt");
        return None;
    }
    if bytes.len() as u64 > MAX_FILE {
        tracing::warn!(
            path = %path.display(),
            max_bytes = MAX_FILE,
            "Ignoring space naming prompt larger than 16 KiB"
        );
        return None;
    }
    let Ok(text) = String::from_utf8(bytes) else {
        tracing::warn!(path = %path.display(), "Ignoring non-UTF-8 space naming prompt");
        return None;
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_owned())
}
