//! A thread's transcript file: every entry of the conversation with its id,
//! across agents, apart from the window attached clients see, which stays
//! trimmed as before.
//!
//! The file is JSON lines, appended to. An entry is written again whenever
//! it changed since it was last written, and the last line for an id wins.
//! A line cut short by a killed program, or one this version cannot read,
//! is skipped.
//!
//! Past [`MAX_FILE`] the file is rewritten without its oldest entries, down
//! to [`TRIM_TO`]. The thread's first prompt is pinned and never trimmed,
//! and each removed run of ids is recorded, so a read of one answers
//! "trimmed" rather than nothing. An entry too large to keep is recorded the
//! same way.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    Error, ThreadId,
    index::{Index, Role, Span},
    page::{HistoryPage, entry_media_bytes, entry_text_bytes},
};
use crate::{Entry, EntryId, EntryKind, OutlineGap, OutlineTurn};

/// The most bytes a transcript file holds.
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
/// What a trimmed file is cut down to, so trimming stays rare.
pub const TRIM_TO: u64 = MAX_FILE / 2;
/// The longest line an entry may take; a larger entry is recorded as
/// trimmed instead.
pub const MAX_LINE: usize = 4 * 1024 * 1024;

/// One line of the file.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", tag = "line")]
enum Line {
    Entry {
        entry: Entry,
        // A user message reconstructed from a provider log without a
        // matching saved prompt may contain embedded files and hidden text.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        replayed: bool,
    },
    Trimmed(Trimmed),
}

/// Entries `from` through `to` that the file no longer holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Trimmed {
    pub from: EntryId,
    pub to: EntryId,
    /// How many of them were prompts; none from programs that did not count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompts: Option<usize>,
}

impl Trimmed {
    /// How many prompts went, when that is known. An entry gone alone was
    /// too large to keep, as no prompt is.
    pub(super) fn prompts(&self) -> Option<usize> {
        self.prompts.or((self.from == self.to).then_some(0))
    }

    /// Takes in `next`, which starts no earlier.
    pub(super) fn join(&mut self, next: Self) {
        let overlap = next.from <= self.to;
        self.prompts = match (self.prompts(), next.prompts()) {
            // The same entries, recorded twice.
            (Some(a), Some(b)) if overlap => Some(a.max(b)),
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            _ => None,
        };
        self.to = self.to.max(next.to);
    }

    pub fn contains(&self, id: EntryId) -> bool {
        (self.from..=self.to).contains(&id)
    }
}

/// What a transcript file holds.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Contents {
    /// Every entry kept, each at its latest, in id order.
    pub entries: Vec<Entry>,
    /// The ranges no longer kept, in id order, none overlapping an entry.
    pub trimmed: Vec<Trimmed>,
}

impl Contents {
    /// Reads the file at `path`; a file that does not exist holds nothing.
    pub fn read(path: &Path) -> Result<Self, Error> {
        Self::read_with_replay(path).map(|(contents, _)| contents)
    }

    /// Read the saved entries and IDs reconstructed without a verified original.
    pub fn read_with_replay(path: &Path) -> Result<(Self, BTreeSet<EntryId>), Error> {
        let bytes = match crate::private::read_up_to(path, MAX_FILE) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
            Err(error) => return Err(error.into()),
        };
        if bytes.len() as u64 > MAX_FILE {
            return Err(Error::TranscriptSize);
        }
        Ok(Self::parse(&bytes, MAX_LINE))
    }

    fn parse(bytes: &[u8], max_line: usize) -> (Self, BTreeSet<EntryId>) {
        let mut replayed = BTreeSet::new();
        let mut entries = BTreeMap::new();
        let mut trimmed = Vec::new();
        for line in bytes.split(|byte| *byte == b'\n') {
            if line.is_empty() || line.len() > max_line {
                continue;
            }
            match serde_json::from_slice::<Line>(line) {
                Ok(Line::Entry {
                    entry,
                    replayed: unverified,
                }) => {
                    if unverified {
                        replayed.insert(entry.id);
                    }
                    entries.insert(entry.id, entry);
                }
                Ok(Line::Trimmed(range)) if range.from <= range.to => trimmed.push(range),
                Ok(Line::Trimmed(_)) | Err(_) => {}
            }
        }
        // What a range says is gone stays gone, even when a later line wrote
        // it again: a tool call that changed after it was trimmed.
        entries.retain(|id, _| !trimmed.iter().any(|range| range.contains(*id)));
        let entries: Vec<Entry> = entries.into_values().collect();
        let trimmed = merge(trimmed, &entries);
        (Self { entries, trimmed }, replayed)
    }

    /// The newest id the file knows of, kept or trimmed.
    pub fn last_id(&self) -> Option<EntryId> {
        let entry = self.entries.last().map(|entry| entry.id);
        let range = self.trimmed.iter().map(|range| range.to).max();
        entry.max(range)
    }

    /// Whether `id` was in the file once and is not any more.
    pub fn is_trimmed(&self, id: EntryId) -> bool {
        self.trimmed.iter().any(|range| range.contains(id))
    }

    /// The thread's first prompt, which trimming never removes.
    fn pinned(&self) -> Option<EntryId> {
        self.entries
            .iter()
            .find(|entry| matches!(entry.kind, EntryKind::User { .. }))
            .map(|entry| entry.id)
    }

    /// Takes in `entries`, each replacing the one with its id.
    fn update(&mut self, entries: &[&Entry]) {
        for entry in entries {
            if self.is_trimmed(entry.id) {
                continue;
            }
            match self.entries.binary_search_by_key(&entry.id, |kept| kept.id) {
                Ok(at) => self.entries[at] = (*entry).clone(),
                Err(at) => self.entries.insert(at, (*entry).clone()),
            }
        }
    }

    /// Drops the oldest entries but the pinned one until the lines left
    /// weigh at most `budget`, recording what went.
    fn trim(&mut self, budget: u64, replayed: &BTreeSet<EntryId>) -> Result<(), Error> {
        let pinned = self.pinned();
        let mut lines: Vec<(&Entry, u64)> = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            lines.push((
                entry,
                entry_line(entry, replayed.contains(&entry.id))?.0.len() as u64,
            ));
        }
        let mut total: u64 = lines.iter().map(|(_, size)| size).sum();
        let mut gone: Vec<Trimmed> = Vec::new();
        for (entry, size) in lines {
            if total <= budget {
                break;
            }
            if Some(entry.id) == pinned {
                continue;
            }
            total -= size;
            gone.push(Trimmed {
                from: entry.id,
                to: entry.id,
                prompts: Some(usize::from(Role::of(entry) == Role::User)),
            });
        }
        if gone.is_empty() {
            return Ok(());
        }
        self.entries.retain(|entry| {
            gone.binary_search_by_key(&entry.id, |gone| gone.from)
                .is_err()
        });
        let mut trimmed = std::mem::take(&mut self.trimmed);
        trimmed.extend(gone);
        self.trimmed = merge(trimmed, &self.entries);
        Ok(())
    }

    fn encode_with_index(&self, replayed: &BTreeSet<EntryId>) -> Result<(Vec<u8>, Index), Error> {
        let mut bytes = Vec::new();
        let mut index = Index::default();
        for range in &self.trimmed {
            serde_json::to_writer(&mut bytes, &Line::Trimmed(*range))?;
            bytes.push(b'\n');
            index.record_trimmed(*range);
        }
        for entry in &self.entries {
            let offset = bytes.len() as u64;
            let (line, trimmed) = entry_line(entry, replayed.contains(&entry.id))?;
            let len = u32::try_from(line.len().saturating_sub(1)).unwrap_or(u32::MAX);
            bytes.extend_from_slice(&line);
            if trimmed {
                index.record_trimmed(Trimmed {
                    from: entry.id,
                    to: entry.id,
                    prompts: Some(0),
                });
            } else {
                index.record_entry(
                    entry.id,
                    Span {
                        offset,
                        len,
                        text_bytes: u32::try_from(entry_text_bytes(entry)).unwrap_or(u32::MAX),
                        media_bytes: u32::try_from(entry_media_bytes(entry)).unwrap_or(u32::MAX),
                        role: Role::of(entry),
                    },
                );
            }
        }
        Ok((bytes, index))
    }
}

/// A transcript file's `bytes`, trimmed as an append would when they outgrew
/// what [`Contents::read`] takes, as rewriting the paths in them can.
pub(super) fn fit(bytes: Vec<u8>) -> Result<Vec<u8>, Error> {
    let over = bytes.len() as u64 > MAX_FILE;
    if !over
        && bytes
            .split(|byte| *byte == b'\n')
            .all(|line| line.len() <= MAX_LINE)
    {
        return Ok(bytes);
    }
    let (mut contents, replayed) = Contents::parse(&bytes, usize::MAX);
    if over {
        contents.trim(TRIM_TO, &replayed)?;
    }
    Ok(contents.encode_with_index(&replayed)?.0)
}

/// `ranges` sorted, with any two that no kept entry separates made one.
fn merge(mut ranges: Vec<Trimmed>, entries: &[Entry]) -> Vec<Trimmed> {
    ranges.sort_by_key(|range| range.from);
    let mut merged: Vec<Trimmed> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(last) = merged.last_mut() {
            let between = entries
                .iter()
                .any(|entry| entry.id > last.to && entry.id < range.from);
            if !between {
                last.join(range);
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

/// `entry` as one line with its line break, plus whether it exceeded
/// [`MAX_LINE`] and was written as a trimmed marker instead.
fn entry_line(entry: &Entry, replayed: bool) -> Result<(Vec<u8>, bool), Error> {
    let mut bytes = serde_json::to_vec(&Line::Entry {
        entry: entry.clone(),
        replayed,
    })?;
    let mut trimmed = false;
    if bytes.len() >= MAX_LINE {
        bytes = serde_json::to_vec(&Line::Trimmed(Trimmed {
            from: entry.id,
            to: entry.id,
            prompts: Some(0),
        }))?;
        trimmed = true;
    }
    bytes.push(b'\n');
    Ok((bytes, trimmed))
}

/// Appends to one thread's transcript file.
#[derive(Debug)]
pub struct Writer {
    dir: PathBuf,
    /// In-memory byte-offset index; eager for fresh files, scanned once on
    /// demand for reopened non-empty files.
    index: Option<Index>,
    path: PathBuf,
    /// The file's size as this writer left it.
    size: u64,
    /// The file may end inside a line, as a killed program or a failed
    /// write leaves it: the next append starts on a line of its own.
    torn: bool,
}

impl Writer {
    /// The writer of thread `id`'s file in `dir`, which may not exist yet.
    pub fn open(dir: &Path, id: &ThreadId) -> Result<Self, Error> {
        let path = super::transcript_path(dir, id);
        let (size, torn) = match std::fs::File::open(&path) {
            Ok(mut file) => {
                let size = file.metadata()?.len();
                (size, size > 0 && !ends_a_line(&mut file)?)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (0, false),
            Err(error) => return Err(error.into()),
        };
        let index = (size == 0).then(Index::default);
        Ok(Self {
            dir: dir.to_owned(),
            index,
            path,
            size,
            torn,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn index(&mut self) -> Result<&Index, Error> {
        if let Some(ref index) = self.index {
            return Ok(index);
        }
        let scanned = Index::scan(&self.path)?;
        Ok(self.index.insert(scanned))
    }

    /// Reads one bounded page of entries strictly older than `before`, skipping
    /// `exclude`, using the in-memory byte-offset index and coalesced range reads.
    pub fn page_before(
        &mut self,
        before: EntryId,
        limit: usize,
        exclude: &BTreeSet<EntryId>,
    ) -> Result<HistoryPage, Error> {
        let path = self.path.clone();
        self.index()?.page_before(&path, before, limit, exclude)
    }

    #[cfg(test)]
    pub(crate) fn page_before_with_stats(
        &mut self,
        before: EntryId,
        limit: usize,
        exclude: &BTreeSet<EntryId>,
    ) -> Result<(HistoryPage, usize), Error> {
        let path = self.path.clone();
        self.index()?
            .page_before_with_stats(&path, before, limit, exclude)
    }

    /// Every prompt strictly older than `before`, skipping `exclude`, as the
    /// conversation's outline names it, and what is missing among them.
    pub fn outline_before(
        &mut self,
        before: EntryId,
        exclude: &BTreeSet<EntryId>,
    ) -> Result<(Vec<OutlineTurn>, Option<OutlineGap>), Error> {
        self.outline_before_with_briefs(before, exclude, |_| false)
    }

    /// Like [Self::outline_before], matching saved briefs against full prompt text.
    pub fn outline_before_with_briefs(
        &mut self,
        before: EntryId,
        exclude: &BTreeSet<EntryId>,
        is_brief: impl Fn(&str) -> bool,
    ) -> Result<(Vec<OutlineTurn>, Option<OutlineGap>), Error> {
        let path = self.path.clone();
        self.index()?
            .outline_before(&path, before, exclude, is_brief)
    }

    /// Reads only the entries named by `ids` via coalesced byte-range reads.
    pub fn read_entries(&mut self, ids: &[EntryId]) -> Result<Vec<Entry>, Error> {
        let path = self.path.clone();
        self.index()?.read_entries(&path, ids)
    }

    /// Writes `entries` at their latest, trimming the file first when they
    /// would take it past [`MAX_FILE`].
    pub fn append(&mut self, entries: &[&Entry]) -> Result<(), Error> {
        self.append_with_replay(entries, &BTreeSet::new())
    }

    /// Keep unmatched provider history readable without treating it as
    /// newly authored text in a future continuation.
    pub fn append_with_replay(
        &mut self,
        entries: &[&Entry],
        replayed: &BTreeSet<EntryId>,
    ) -> Result<(), Error> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut bytes = Vec::new();
        if self.torn {
            bytes.push(b'\n');
        }
        let mut updates: Vec<(EntryId, Option<Span>)> = if self.index.is_some() {
            Vec::with_capacity(entries.len())
        } else {
            Vec::new()
        };
        for entry in entries {
            let offset = self.size.saturating_add(bytes.len() as u64);
            let (line, trimmed) = entry_line(entry, replayed.contains(&entry.id))?;
            let len = u32::try_from(line.len().saturating_sub(1)).unwrap_or(u32::MAX);
            bytes.extend_from_slice(&line);
            if self.index.is_some() {
                if trimmed {
                    updates.push((entry.id, None));
                } else {
                    updates.push((
                        entry.id,
                        Some(Span {
                            offset,
                            len,
                            text_bytes: u32::try_from(entry_text_bytes(entry)).unwrap_or(u32::MAX),
                            media_bytes: u32::try_from(entry_media_bytes(entry))
                                .unwrap_or(u32::MAX),
                            role: Role::of(entry),
                        }),
                    ));
                }
            }
        }
        if self.size + bytes.len() as u64 > MAX_FILE {
            return self.rewrite(entries, replayed);
        }
        crate::private::create_dir(&self.dir)?;
        let written =
            crate::private::open_append(&self.path).and_then(|mut file| file.write_all(&bytes));
        // A write that failed part way may have left half a line.
        self.torn = written.is_err();
        written?;
        self.size += bytes.len() as u64;
        if let Some(index) = &mut self.index {
            for (id, span) in updates {
                match span {
                    Some(span) => index.record_entry(id, span),
                    None => index.record_trimmed(Trimmed {
                        from: id,
                        to: id,
                        prompts: Some(0),
                    }),
                }
            }
        }
        Ok(())
    }

    /// Rewrites the file with `entries` taken in and its oldest entries
    /// trimmed to [`TRIM_TO`], in one rename.
    fn rewrite(&mut self, entries: &[&Entry], new_replay: &BTreeSet<EntryId>) -> Result<(), Error> {
        // A file that does not read is never replaced by less.
        let (mut contents, mut replayed) = Contents::read_with_replay(&self.path)?;
        replayed.extend(new_replay);
        contents.update(entries);
        contents.trim(TRIM_TO, &replayed)?;
        let (bytes, index) = contents.encode_with_index(&replayed)?;
        crate::private::write(&self.dir, &self.path, &bytes)?;
        self.index = Some(index);
        self.size = bytes.len() as u64;
        self.torn = false;
        Ok(())
    }

    /// Trims the file down to `budget` bytes now, for tests of trimming
    /// without writing [`MAX_FILE`] bytes.
    #[cfg(test)]
    pub(crate) fn trim_to(&mut self, budget: u64) -> Result<(), Error> {
        let (mut contents, replayed) = Contents::read_with_replay(&self.path)?;
        contents.trim(budget, &replayed)?;
        let (bytes, index) = contents.encode_with_index(&replayed)?;
        crate::private::write(&self.dir, &self.path, &bytes)?;
        self.index = Some(index);
        self.size = bytes.len() as u64;
        self.torn = false;
        Ok(())
    }
}

/// Whether `file`'s last byte ends a line.
fn ends_a_line(file: &mut std::fs::File) -> io::Result<bool> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0];
    file.read_exact(&mut last)?;
    Ok(last[0] == b'\n')
}
