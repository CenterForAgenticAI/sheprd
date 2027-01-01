//! Carrying a whole thread to another computer, as Teleport does: its record
//! and transcript file, beside the agent's own session, so the chat goes on
//! there with its history. A single-chat move ([`crate::continuation`]) hands
//! over an excerpt to a new session instead.
//!
//! The packed form is the record as one JSON line, then the transcript file
//! as it is, so its paths can be rewritten line by line on the way.

use std::{
    fs,
    io::{self, BufRead as _, BufReader, Read, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

use super::{
    Error, Lock, MAX_RECORD_SIZE, Record, Stored, ThreadId,
    file::{self, MAX_FILE},
    record_path, transcript_path,
};
use crate::{Agent, EntryId, Transcript, continuation};

/// The extension an earlier transcript of a thread that comes back keeps,
/// numbered from the second one on.
const REPLACED_EXTENSION: &str = "replaced";

/// What a live chat says of itself, for a move to continue it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Live {
    /// The agent holding the conversation; none while the first one starts.
    #[serde(default)]
    pub agent: Option<Agent>,
    /// Nothing runs, waits, or is queued in it.
    pub idle: bool,
    /// Its newest entry: another one means the conversation went on.
    #[serde(default)]
    pub last: Option<EntryId>,
    /// The agent's own session, once it opened.
    #[serde(default)]
    pub session: Option<String>,
    /// The thread it keeps; none before its first prompt.
    #[serde(default)]
    pub thread: Option<ThreadId>,
}

impl Live {
    /// Reads the chat showing `transcript`, whose threads are kept in `dir`.
    pub fn of(transcript: &Transcript, dir: &Path) -> Self {
        let thread = transcript.thread.as_ref();
        let segment = thread.and_then(|thread| thread.current());
        let kept = thread
            .map(|thread| thread.id)
            .filter(|id| record_path(dir, id).is_file());
        Self {
            agent: segment.map(|segment| segment.agent),
            // A chat nothing was sent to may still be starting or signing
            // in: there is no turn or history for a move to cut short.
            idle: if kept.is_some() {
                continuation::idle(transcript)
            } else {
                transcript.turn.is_none() && transcript.queued.is_empty()
            },
            last: transcript.entries.last().map(|entry| entry.id),
            session: segment.and_then(|segment| segment.session.clone()),
            thread: kept,
        }
    }
}

/// Packs thread `id` of `dir` into `out`. The chat may still run: it is up
/// to the caller to see that it stays idle meanwhile. A thread already
/// moving, or moved, by a single-chat move is refused.
pub fn export(dir: &Path, id: ThreadId, mut out: impl Write) -> Result<(), Error> {
    if continuation::read(dir, id)?.is_some() {
        return Err(Error::Moving);
    }
    let record = Record::read(&record_path(dir, &id))?;
    serde_json::to_writer(&mut out, &Stored::from(&record))?;
    out.write_all(b"\n")?;
    let transcript = fs::File::open(transcript_path(dir, &id))?;
    io::copy(&mut transcript.take(MAX_FILE), &mut out)?;
    out.flush()?;
    Ok(())
}

/// Unpacks thread `id` into `dir`, for a chat working in `cwd`. Refused when
/// `input` holds another thread, so what the other computer sends cannot
/// choose which one here is written, and while a chat here holds it. A copy
/// that was left here, as when work comes back, is replaced; its transcript
/// stays beside the new one.
pub fn import(dir: &Path, id: ThreadId, cwd: &Path, input: impl Read) -> Result<(), Error> {
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    (&mut input)
        .take(MAX_RECORD_SIZE + 1)
        .read_until(b'\n', &mut line)?;
    if line.len() as u64 > MAX_RECORD_SIZE {
        return Err(Error::Size);
    }
    let mut record = Record::try_from(serde_json::from_slice::<Stored>(&line)?)?;
    if record.thread.id != id {
        return Err(Error::Other);
    }
    record.cwd = cwd.to_owned();
    record.validate()?;
    let mut transcript = Vec::new();
    // Longer paths there may have grown it past what a chat reads.
    let limit = MAX_FILE * 2;
    input.take(limit + 1).read_to_end(&mut transcript)?;
    if transcript.len() as u64 > limit {
        return Err(Error::TranscriptSize);
    }
    let transcript = file::fit(transcript)?;
    let _lock = Lock::acquire(dir, &id)?;
    if continuation::read(dir, id)?.is_some() {
        return Err(Error::Moving);
    }
    // The incoming record decides even when a previous visit left a
    // local journal. Preserve its receipts and held rows independently.
    record.thread.withdrawals.get_or_insert_default();
    let path = transcript_path(dir, &id);
    if path.is_file() {
        keep_replaced(&path)?;
    }
    crate::private::write(dir, &path, &transcript)?;
    record.write(dir)?;
    Ok(())
}

/// Copies the transcript at `path` beside itself, never over an earlier
/// copy: a move tried twice must not lose what was here before the first.
fn keep_replaced(path: &Path) -> Result<(), Error> {
    let current = fs::read(path)?;
    let mut copy = path.with_extension(REPLACED_EXTENSION);
    let mut number = 2;
    while copy.try_exists()? {
        if fs::read(&copy)? == current {
            return Ok(());
        }
        copy = path.with_extension(format!("{REPLACED_EXTENSION}-{number}"));
        number += 1;
    }
    let dir = path.parent().ok_or(Error::Path)?;
    crate::private::write(dir, &copy, &current)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
