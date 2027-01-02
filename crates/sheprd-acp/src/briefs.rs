//! Briefs: prompts another agent wrote, such as the one `sheprd chat new
//! --prompt` starts a chat with (`--brief-file`, `--brief-from`).
//!
//! The chat marks a brief's entry with `Change::Brief` so clients can show
//! it as a document rather than the person's words. The agent's own log has
//! no room for the mark, so a small private JSON file per agent session,
//! beside the restore records, keeps a checksum of each brief's text and who
//! wrote it. The same file keeps the launching chat's opaque identity even
//! for sessions that never receive a brief. A file that is missing, too
//! large, or no longer decodes marks nothing.

mod error;

pub use error::Error;

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use sheprd_chat_protocol::brief::saved::{self, File, path};
pub(crate) use sheprd_chat_protocol::brief::saved::{Known, MAX_WORKTREES, checksum};
use sheprd_chat_protocol::{
    Agent, MAX_BRIEFS, MAX_PROMPT_SIZE, StartedWorktree, restore,
    thread::{self, CreatorThread, ThreadId},
};
#[cfg(test)]
use sheprd_chat_protocol::{brief::saved::MAX_FILE, restore::MAX_SESSION_ID};

/// The longest path or branch of one, in bytes.
pub(crate) const MAX_WORKTREE_PATH: usize = 512;
/// Session files kept; saving past it removes the oldest.
const MAX_FILES: usize = 512;
/// Directory entries looked at when pruning.
const MAX_ENTRIES: usize = 4096;

/// A brief the chat program was started with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Brief {
    pub from: Option<Agent>,
    pub text: String,
}

/// Reads the brief at `path` and removes the file, which the app wrote for
/// this chat alone; a file over [`MAX_PROMPT_SIZE`] is refused.
pub(crate) fn take(path: &Path, from: Option<Agent>) -> Result<Brief, Error> {
    let read = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    let mut bytes = Vec::new();
    let opened = fs::File::open(path).map_err(read)?;
    let _ = fs::remove_file(path);
    opened
        .take(MAX_PROMPT_SIZE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(read)?;
    if bytes.len() > MAX_PROMPT_SIZE {
        return Err(Error::TooLong);
    }
    let text = String::from_utf8(bytes).map_err(Error::NotUtf8)?;
    if text.trim().is_empty() {
        return Err(Error::Empty);
    }
    Ok(Brief { from, text })
}

/// Where the files live: `briefs` beside the chats' restore records.
pub(crate) fn dir() -> Option<PathBuf> {
    let restore = restore::restore_dir()?;
    Some(restore.parent()?.join("briefs"))
}

/// The briefs and creator kept for `session`.
pub(crate) fn load(dir: &Path, session: &str) -> File {
    saved::read(dir, session).unwrap_or_default()
}

/// A chat can open without a brief, or receive its first prompt later.
pub(crate) fn save_creator(
    dir: &Path,
    session: &str,
    creator: &str,
    thread: Option<ThreadId>,
    task: Option<&str>,
) -> Result<(), Error> {
    let mut file = load(dir, session);
    if file.creator.as_deref() == Some(creator)
        && file.creator_thread == thread
        && file.task.as_deref() == task
    {
        return Ok(());
    }
    file.creator = Some(creator.to_owned());
    file.creator_thread = thread;
    file.task = task.map(str::to_owned);
    write(dir, session, &file)
}

/// Keeps the worktrees the agent of `session` made and that still stand.
pub(crate) fn save_worktrees(
    dir: &Path,
    session: &str,
    worktrees: &[StartedWorktree],
) -> Result<(), Error> {
    let mut file = load(dir, session);
    if file.worktrees == worktrees {
        return Ok(());
    }
    file.worktrees = worktrees.to_vec();
    write(dir, session, &file)
}

/// The thread of the chat `creator` names, for a link saved without one: a
/// chat that still has its restore record names its thread there. `dir` is
/// where briefs are kept, beside those records.
pub(crate) fn trace_creator(dir: &Path, creator: &str) -> Option<ThreadId> {
    restore::list(&dir.with_file_name("restore"), None)
        .records
        .into_iter()
        .map(|(record, _)| record)
        .find(|record| record.endpoint.chat_target() == creator)?
        .thread
}

/// `id` with the title its record in the threads beside `dir` has now.
pub(crate) fn creator_thread(dir: &Path, id: ThreadId) -> CreatorThread {
    let path = thread::record_path(&dir.with_file_name("threads"), &id);
    let title = thread::Record::read(&path)
        .ok()
        .map(|record| record.title)
        .filter(|title| !title.trim().is_empty());
    CreatorThread { id, title }
}

/// Keeps `brief` among `session`'s; past [`MAX_BRIEFS`] the oldest go, but
/// for the first, which the chat was usually started with.
pub(crate) fn save(dir: &Path, session: &str, brief: Known) -> Result<(), Error> {
    let mut file = load(dir, session);
    file.briefs.retain(|known| known.sum != brief.sum);
    file.briefs.push(brief);
    let excess = file.briefs.len().saturating_sub(MAX_BRIEFS);
    file.briefs.drain(1..1 + excess);
    write(dir, session, &file)
}

/// Replace the file whole so a reader never sees half of it.
fn write(dir: &Path, session: &str, file: &File) -> Result<(), Error> {
    let Some(target) = path(dir, session) else {
        return Ok(());
    };
    let bytes = serde_json::to_vec(file).map_err(Error::Encode)?;
    let failed = |source| Error::Save {
        path: dir.to_owned(),
        source,
    };
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).map_err(failed)?;
    prune(dir, &target, MAX_FILES);
    let temporary = target.with_extension(format!("tmp-{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&temporary)
        .and_then(|mut file| file.write_all(&bytes))
        .and_then(|()| fs::rename(&temporary, &target));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written.map_err(failed)
}

/// Removes the oldest session files once [`MAX_FILES`] are kept, sparing
/// `keep`; at most [`MAX_ENTRIES`] directory entries are looked at.
pub(crate) fn prune(dir: &Path, keep: &Path, limit: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .take(MAX_ENTRIES)
        .filter_map(Result::ok)
        .filter(|entry| entry.path() != keep)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    // Room for the file about to be written.
    let excess = (files.len() + 1).saturating_sub(limit);
    if excess == 0 {
        return;
    }
    files.sort();
    for (_, path) in files.into_iter().take(excess) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
