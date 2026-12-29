//! While a chat goes unused, whether or not its agent sleeps, the
//! conversation waits on disk instead of in memory. Everything else stays, so the chat keeps its pane, its clients,
//! its draft, its watches, and its place in the thread.
//!
//! Every input brings the conversation back before it is handled, and so do
//! timers that may read it and changes to an entry: nothing else ever sees,
//! sends, or saves a transcript without its entries.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Read, Seek, Write},
    path::Path,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{Change, Entry, EntryId, NoticeLevel};

use super::{Session, Update};

/// How long after its last input a chat at rest puts its conversation
/// away: a client that attaches often asks for more right after.
const AFTER: Duration = Duration::from_secs(10);

/// The entries a session holds, and those its thread matches against.
#[derive(Debug, Default, Deserialize, Serialize)]
pub(super) struct Entries {
    pub transcript: Vec<Entry>,
    pub recovery: Vec<Entry>,
    pub recovered: BTreeMap<EntryId, Entry>,
}

#[derive(Default)]
pub(super) struct Shelf {
    due: Option<Instant>,
    /// Private and already unlinked: it goes with the program.
    file: Option<File>,
}

impl Shelf {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.due
    }

    pub(super) fn holds(&self) -> bool {
        self.file.is_some()
    }

    /// Leaves nothing to read back.
    #[cfg(test)]
    pub(super) fn spoil(&mut self) {
        self.file = tempfile::tempfile().ok();
    }
}

fn write(dir: &Path, entries: &Entries) -> std::io::Result<File> {
    let mut out = BufWriter::new(tempfile::tempfile_in(dir)?);
    serde_json::to_writer(&mut out, entries)?;
    out.flush()?;
    out.into_inner()
        .map_err(std::io::IntoInnerError::into_error)
}

fn read(mut file: File) -> std::io::Result<Entries> {
    file.rewind()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

impl<R: FnMut(Update)> Session<R> {
    /// Starts the wait again, for a chat at rest.
    pub(super) fn shelve_later(&mut self, now: Instant) {
        self.shelf.due = self.rests().then(|| now + AFTER);
    }

    /// Puts the conversation away once it is due. One that cannot be
    /// written stays in memory.
    pub(super) fn shelve_at(&mut self, now: Instant) {
        if self.shelf.due.is_none_or(|due| now < due) {
            return;
        }
        self.shelf.due = None;
        if !self.rests() || self.shelf.holds() {
            return;
        }
        self.release_images();
        // Only written entries can be paged back in should the read fail.
        self.keep_entries();
        // The thread's own folder is private and on disk, where the system's
        // temporary one may itself be memory.
        let Some(keep) = self.keep.as_mut() else {
            return;
        };
        let mut entries = Entries {
            transcript: std::mem::take(&mut self.transcript.entries),
            ..Entries::default()
        };
        keep.swap_entries(&mut entries);
        match write(&keep.dir, &entries) {
            Ok(file) => {
                self.shelf.file = Some(file);
                drop(entries);
                crate::memory::release();
            }
            Err(_) => {
                keep.swap_entries(&mut entries);
                self.transcript.entries = entries.transcript;
            }
        }
    }

    /// Brings the conversation back, if it is away.
    pub(super) fn unshelve(&mut self) {
        let Some(file) = self.shelf.file.take() else {
            return;
        };
        self.shelve_later(Instant::now());
        match read(file) {
            Ok(mut entries) => {
                if let Some(keep) = &mut self.keep {
                    keep.swap_entries(&mut entries);
                }
                self.transcript.entries = entries.transcript;
            }
            Err(error) => {
                // The thread still has it all, page by page. So does the
                // saved history, which what is left here must not replace.
                self.checkpoint = None;
                self.transcript.truncated = true;
                self.totals = super::totals::Totals::default();
                self.notice(
                    NoticeLevel::Warning,
                    format!("Earlier messages could not be read back: {error}"),
                );
            }
        }
    }

    /// Before `change` applies: one to an entry needs them all.
    pub(super) fn unshelve_for(&mut self, change: &Change) {
        if self.shelf.holds()
            && matches!(
                change,
                Change::Push { .. }
                    | Change::Append { .. }
                    | Change::Replace { .. }
                    | Change::Truncate { .. }
                    | Change::Brief { .. }
            )
        {
            self.unshelve();
        }
    }
}
