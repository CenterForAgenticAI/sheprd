//! Compact in-memory byte-offset index over a thread's JSONL transcript file.
//!
//! Instead of reading and deserializing the entire (up to 64 MiB) transcript
//! file on every history page request, [`Index`] maps each [`EntryId`] to its
//! latest `(offset, len)` byte span on disk. Paging backwards becomes
//! `O(log N + K)` in-memory selection followed by coalesced sequential reads
//! covering only the requested page's bytes.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, BufRead as _, BufReader, Read as _, Seek as _, SeekFrom},
    path::Path,
};

use serde::Deserialize;

use super::{
    Error,
    file::{MAX_FILE, MAX_LINE, Trimmed},
    page::{HistoryPage, MAX_HISTORY_PAGE_BYTES, MAX_HISTORY_PAGE_ENTRIES, MAX_HISTORY_PAGE_MEDIA},
};
use crate::{
    Entry, EntryId, EntryKind,
    outline::{self, MAX_OUTLINE_SUMMARIES, MAX_OUTLINE_TURNS, OutlineGap, OutlineTurn},
};

/// Read buffer used for one-time index scans of an existing transcript file.
const SCAN_BUFFER: usize = 256 * 1024;
/// Adjacent entry spans separated by at most this gap are read in one syscall.
const COALESCE_GAP: u64 = 64 * 1024;
/// Largest single coalesced read chunk, keeping scratch memory bounded.
const MAX_COALESCE_CHUNK: usize = 4 * 1024 * 1024;

/// Where one entry's latest JSONL line lives on disk, plus its budget weights.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Span {
    pub(crate) offset: u64,
    pub(crate) len: u32,
    pub(crate) text_bytes: u32,
    pub(crate) media_bytes: u32,
    pub(crate) role: Role,
}

/// What an entry is to the conversation's outline.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Role {
    User,
    Agent,
    #[default]
    #[serde(other)]
    Other,
}

impl Role {
    pub(crate) fn of(entry: &Entry) -> Self {
        match entry.kind {
            EntryKind::User { .. } => Self::User,
            EntryKind::Agent { .. } => Self::Agent,
            _ => Self::Other,
        }
    }
}

/// Lightweight line header used during [`Index::scan`] so large tool outputs,
/// diffs, and images are skipped without heap allocation.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case", tag = "line")]
enum LineMeta {
    Entry { entry: EntryMeta },
    Trimmed(Trimmed),
}

#[derive(Deserialize)]
struct EntryMeta {
    id: EntryId,
    kind: KindMeta,
}

#[derive(Deserialize)]
struct KindMeta {
    #[serde(rename = "type")]
    role: Role,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", tag = "line")]
enum EntryLine {
    Entry { entry: Entry },
    Trimmed(serde::de::IgnoredAny),
}

/// Byte-offset index of a thread's transcript file.
#[derive(Clone, Debug, Default)]
pub(crate) struct Index {
    entries: BTreeMap<EntryId, Span>,
    trimmed: Vec<Trimmed>,
}

impl Index {
    /// Builds an index by scanning `path` once without allocating entry bodies.
    pub(crate) fn scan(path: &Path) -> Result<Self, Error> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
        };
        if file.metadata()?.len() > MAX_FILE {
            return Err(Error::TranscriptSize);
        }
        let mut reader = BufReader::with_capacity(SCAN_BUFFER, file);
        let mut line = Vec::with_capacity(4096);
        let mut offset = 0u64;
        let mut index = Self::default();
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line)?;
            if read == 0 {
                break;
            }
            let line_offset = offset;
            offset = offset.saturating_add(read as u64);
            let slice = line.strip_suffix(b"\n").unwrap_or(&line);
            if slice.is_empty() || slice.len() > MAX_LINE {
                continue;
            }
            match serde_json::from_slice::<LineMeta>(slice) {
                Ok(LineMeta::Entry { entry }) => {
                    let len = u32::try_from(slice.len()).unwrap_or(u32::MAX);
                    // Conservative weight until exact weights are known; single-entry
                    // pages still guarantee forward progress.
                    index.entries.insert(
                        entry.id,
                        Span {
                            offset: line_offset,
                            len,
                            text_bytes: len,
                            media_bytes: 0,
                            role: entry.kind.role,
                        },
                    );
                }
                Ok(LineMeta::Trimmed(range)) if range.from <= range.to => {
                    index.trimmed.push(range);
                }
                Ok(LineMeta::Trimmed(_)) | Err(_) => {}
            }
        }
        index
            .entries
            .retain(|id, _| !index.trimmed.iter().any(|range| range.contains(*id)));
        index.trimmed = merge_trimmed(index.trimmed, &index.entries);
        Ok(index)
    }

    pub(crate) fn record_entry(&mut self, id: EntryId, span: Span) {
        if self.trimmed.iter().any(|range| range.contains(id)) {
            return;
        }
        self.entries.insert(id, span);
    }

    pub(crate) fn record_trimmed(&mut self, range: Trimmed) {
        if range.from > range.to {
            return;
        }
        self.entries.retain(|id, _| !range.contains(*id));
        self.trimmed.push(range);
        let trimmed = std::mem::take(&mut self.trimmed);
        self.trimmed = merge_trimmed(trimmed, &self.entries);
    }

    /// Reads up to `limit` entries strictly before `before`, skipping `exclude`,
    /// reading only the coalesced byte ranges of the selected entries from `path`.
    pub(crate) fn page_before(
        &self,
        path: &Path,
        before: EntryId,
        limit: usize,
        exclude: &BTreeSet<EntryId>,
    ) -> Result<HistoryPage, Error> {
        let (page, _) = self.page_before_with_stats(path, before, limit, exclude)?;
        Ok(page)
    }

    pub(crate) fn page_before_with_stats(
        &self,
        path: &Path,
        before: EntryId,
        limit: usize,
        exclude: &BTreeSet<EntryId>,
    ) -> Result<(HistoryPage, usize), Error> {
        let cap = if limit == 0 {
            MAX_HISTORY_PAGE_ENTRIES
        } else {
            limit.min(MAX_HISTORY_PAGE_ENTRIES)
        };
        let mut selected: Vec<Span> = Vec::new();
        let mut text = 0usize;
        let mut media = 0usize;
        let mut has_more = false;

        for (&id, &span) in self.entries.range(..before).rev() {
            if exclude.contains(&id) {
                continue;
            }
            let entry_text = span.text_bytes as usize;
            let entry_media = span.media_bytes as usize;
            if !selected.is_empty()
                && (selected.len() >= cap
                    || text.saturating_add(entry_text) > MAX_HISTORY_PAGE_BYTES
                    || media.saturating_add(entry_media) > MAX_HISTORY_PAGE_MEDIA)
            {
                has_more = true;
                break;
            }
            text = text.saturating_add(entry_text);
            media = media.saturating_add(entry_media);
            selected.push(span);
        }

        let (entries, bytes_read) = read_spans(path, &mut selected)?;
        let trimmed = !has_more && self.trimmed.iter().any(|range| range.from < before);
        Ok((
            HistoryPage {
                entries,
                has_more,
                trimmed,
            },
            bytes_read,
        ))
    }

    /// Every prompt strictly before `before` but those in `exclude`, each
    /// with the start of its reply, reading only those entries.
    pub(crate) fn outline_before(
        &self,
        path: &Path,
        before: EntryId,
        exclude: &BTreeSet<EntryId>,
    ) -> Result<(Vec<OutlineTurn>, Option<OutlineGap>), Error> {
        let mut turns: Vec<(Span, Option<Span>)> = Vec::new();
        // Whether the next reply is the last turn's: the one that came
        // before any other prompt, even past `before`.
        let mut unanswered = false;
        for (&id, &span) in &self.entries {
            if id >= before && !unanswered {
                break;
            }
            match span.role {
                Role::User => {
                    unanswered = id < before && !exclude.contains(&id);
                    if unanswered {
                        turns.push((span, None));
                    }
                }
                Role::Agent if unanswered => {
                    if let Some((_, reply)) = turns.last_mut() {
                        *reply = Some(span);
                    }
                    unanswered = false;
                }
                Role::Agent | Role::Other => {}
            }
        }
        // The first prompt stays, so the conversation's start does.
        let unnamed = turns.len().saturating_sub(MAX_OUTLINE_TURNS);
        if unnamed > 0 {
            turns.drain(1..=unnamed);
        }
        let mut spans: Vec<Span> = turns
            .into_iter()
            .flat_map(|(prompt, reply)| std::iter::once(prompt).chain(reply))
            .collect();
        let (entries, _) = read_spans(path, &mut spans)?;
        let mut turns = outline::turns(&entries);
        outline::bound_summaries(&mut turns, MAX_OUTLINE_SUMMARIES);
        let gap = turns.first().and_then(|first| {
            let deleted = self
                .trimmed
                .iter()
                .filter(|range| range.from > first.id && range.from < before)
                .try_fold(0usize, |sum, range| Some(sum + range.prompts()?));
            let prompts = deleted.map(|deleted| deleted + unnamed);
            (prompts != Some(0)).then_some(OutlineGap {
                after: first.id,
                deleted: deleted != Some(0),
                prompts,
            })
        });
        Ok((turns, gap))
    }

    /// Reads only the specific entries named by `ids` via coalesced range reads.
    pub(crate) fn read_entries(&self, path: &Path, ids: &[EntryId]) -> Result<Vec<Entry>, Error> {
        let mut selected: Vec<Span> = ids
            .iter()
            .filter_map(|id| self.entries.get(id).copied())
            .collect();
        let (entries, _) = read_spans(path, &mut selected)?;
        Ok(entries)
    }
}

/// Reads and deserializes only `spans` from `path`, sorting by file offset and
/// coalescing nearby spans into sequential chunks so contiguous turns read in
/// one syscall.
fn read_spans(path: &Path, spans: &mut [Span]) -> Result<(Vec<Entry>, usize), Error> {
    if spans.is_empty() {
        return Ok((Vec::new(), 0));
    }
    spans.sort_unstable_by_key(|span| span.offset);
    let mut file = File::open(path)?;
    let mut entries = Vec::with_capacity(spans.len());
    let mut scratch = Vec::new();
    let mut total_bytes = 0usize;

    let mut i = 0;
    while i < spans.len() {
        let chunk_start = spans[i].offset;
        let mut chunk_end = chunk_start.saturating_add(u64::from(spans[i].len));
        let mut j = i + 1;
        while j < spans.len() {
            let next_start = spans[j].offset;
            let next_end = next_start.saturating_add(u64::from(spans[j].len));
            let gap = next_start.saturating_sub(chunk_end);
            let combined = next_end.saturating_sub(chunk_start);
            if gap <= COALESCE_GAP && combined <= MAX_COALESCE_CHUNK as u64 {
                chunk_end = chunk_end.max(next_end);
                j += 1;
            } else {
                break;
            }
        }
        let chunk_len = usize::try_from(chunk_end.saturating_sub(chunk_start))
            .map_err(|_| Error::TranscriptSize)?;
        scratch.resize(chunk_len, 0);
        file.seek(SeekFrom::Start(chunk_start))?;
        file.read_exact(&mut scratch)?;
        total_bytes = total_bytes.saturating_add(chunk_len);

        for span in &spans[i..j] {
            let rel_start = (span.offset - chunk_start) as usize;
            let rel_end = rel_start + span.len as usize;
            if let Ok(EntryLine::Entry { entry }) =
                serde_json::from_slice::<EntryLine>(&scratch[rel_start..rel_end])
            {
                entries.push(entry);
            }
        }
        i = j;
    }

    entries.sort_unstable_by_key(|entry| entry.id);
    Ok((entries, total_bytes))
}

fn merge_trimmed(mut ranges: Vec<Trimmed>, entries: &BTreeMap<EntryId, Span>) -> Vec<Trimmed> {
    ranges.sort_by_key(|range| range.from);
    let mut merged: Vec<Trimmed> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(last) = merged.last_mut() {
            if range.from <= last.to {
                last.join(range);
                continue;
            }
            let between = entries
                .range((
                    std::ops::Bound::Excluded(last.to),
                    std::ops::Bound::Excluded(range.from),
                ))
                .next()
                .is_some();
            if !between {
                last.join(range);
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
