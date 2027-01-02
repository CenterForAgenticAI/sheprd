//! The day journal: what the person did in the app and when, so a day can be
//! shown again. Off unless `[day_journal] enabled` is set.
//!
//! One private JSON Lines file per local day in the state directory. An entry
//! names things by id (a host, workspace, tab, chat, or pull request) and
//! says what was done by name. It never holds typed text, prompts, terminal
//! output, page addresses, or titles; what an agent said and did is in Traces,
//! which a chat's `session` leads to. A place also keeps its workspace's label
//! and folder, since an id means nothing once the workspace is closed.
//!
//! Nothing here is replicated or sent anywhere. Every call blocks on the disk.

mod model;
#[cfg(test)]
mod tests;

pub use model::{Change, Entry, Event, Group, Place, Pull, Scroll, View};

use crate::{Error, Result};
use chrono::{Local, NaiveDate, TimeZone};
use serde::Deserialize;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// The most one day's file grows to; what comes after is dropped.
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// Days kept, today included.
pub const KEEP_DAYS: i64 = 90;
const EXTENSION: &str = "jsonl";

/// The `[day_journal]` settings.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
}

/// The folder of day files in the app's state directory.
pub fn dir() -> Option<PathBuf> {
    Some(sheprd_client::local_path::state_dir()?.join("day-journal"))
}

pub fn file(dir: &Path, day: NaiveDate) -> PathBuf {
    dir.join(format!("{day}.{EXTENSION}"))
}

/// The local day `at` (Unix milliseconds) falls on.
pub fn day_of(at: i64) -> Option<NaiveDate> {
    Local
        .timestamp_millis_opt(at)
        .single()
        .map(|time| time.date_naive())
}

/// The days with a file, oldest first. Other files are left alone.
pub fn days(dir: &Path) -> Result<Vec<NaiveDate>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(failed(dir)(source)),
    };
    let mut days = Vec::new();
    for entry in entries {
        let path = entry.map_err(failed(dir))?.path();
        if path.extension().is_some_and(|found| found == EXTENSION)
            && let Some(day) = path.file_stem().and_then(|stem| stem.to_str())
            && let Ok(day) = day.parse()
        {
            days.push(day);
        }
    }
    days.sort_unstable();
    Ok(days)
}

/// Adds `entries` to the files of the days they happened on. Returns how many
/// were dropped because their day's file is full.
pub fn append(dir: &Path, entries: &[Entry]) -> Result<usize> {
    append_within(dir, entries, MAX_BYTES)
}

fn append_within(dir: &Path, entries: &[Entry], limit: u64) -> Result<usize> {
    let mut dropped = 0;
    for run in entries.chunk_by(|a, b| day_of(a.at) == day_of(b.at)) {
        let Some(day) = run.first().and_then(|entry| day_of(entry.at)) else {
            dropped += run.len();
            continue;
        };
        dropped += append_day(&file(dir, day), run, limit)?;
    }
    Ok(dropped)
}

fn append_day(path: &Path, entries: &[Entry], limit: u64) -> Result<usize> {
    sheprd_client::private_file::prepare(path)?;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .append(true)
        .open(path)
        .map_err(failed(path))?;
    let length = file.metadata().map_err(failed(path))?.len();
    let mut bytes = Vec::new();
    if length > 0 {
        // A write cut short by a crash leaves half a line. Ending it keeps
        // the next entry whole; a reader skips the half.
        let mut last = [0];
        file.seek(SeekFrom::End(-1)).map_err(failed(path))?;
        file.read_exact(&mut last).map_err(failed(path))?;
        if last != *b"\n" {
            bytes.push(b'\n');
        }
    }
    let mut written = 0;
    for entry in entries {
        let line = serde_json::to_vec(entry).map_err(Error::State)?;
        if length + (bytes.len() + line.len() + 1) as u64 > limit {
            break;
        }
        bytes.extend_from_slice(&line);
        bytes.push(b'\n');
        written += 1;
    }
    if written > 0 {
        file.write_all(&bytes).map_err(failed(path))?;
    }
    Ok(entries.len() - written)
}

/// A day as recorded, in time order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub entries: Vec<Entry>,
    /// Lines that did not read, such as one a crash cut short.
    pub unreadable: usize,
}

/// Reads `day`: empty when nothing was recorded on it.
pub fn read(dir: &Path, day: NaiveDate) -> Result<Day> {
    let path = file(dir, day);
    let file = match fs::File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Day::default()),
        Err(source) => return Err(failed(&path)(source)),
    };
    let mut read = Day::default();
    // One byte over, so a file at the limit still reads whole.
    for line in BufReader::new(file.take(MAX_BYTES + 1)).split(b'\n') {
        let line = line.map_err(failed(&path))?;
        if line.is_empty() {
            continue;
        }
        match serde_json::from_slice(&line) {
            Ok(entry) => read.entries.push(entry),
            Err(_) => read.unreadable += 1,
        }
    }
    read.entries.sort_by_key(|entry: &Entry| entry.at);
    Ok(read)
}

/// Removes the files of days more than [`KEEP_DAYS`] back from `today`.
pub fn prune(dir: &Path, today: NaiveDate) -> Result<usize> {
    let mut removed = 0;
    for day in days(dir)? {
        if (today - day).num_days() >= KEEP_DAYS {
            let path = file(dir, day);
            fs::remove_file(&path).map_err(failed(&path))?;
            removed += 1;
        }
    }
    Ok(removed)
}

fn failed(path: &Path) -> impl FnOnce(io::Error) -> Error {
    let path = path.to_owned();
    move |source| Error::DayJournal { path, source }
}
