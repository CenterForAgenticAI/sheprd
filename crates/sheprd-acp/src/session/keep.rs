//! Keeping the chat's thread on disk (`sheprd_chat_protocol::thread`): its
//! record, once a prompt reached an agent, and every entry in the thread's
//! transcript file.
//!
//! Entries change as they stream, so the session marks each one it pushes,
//! appends to, or replaces, and writes the marked ones at their latest when
//! a turn ends, the agent changes, the chat ends, enough of them wait, or
//! the transcript is about to drop them. A failure to write is said once in
//! the chat, and the thread is no longer kept.

mod replay;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use sheprd_chat_protocol::{
    Change, Command, CommandId, Entry, EntryId, EntryKind, OptionCategory, OptionKind, Rejection,
    ServerMessage, Status, ToolContent, Transcript,
    thread::{self, Record, Thread, ThreadId, file},
};

use crate::session::{ConnId, Session, Update, now_ms};

/// Entries marked before they are written without waiting for the turn.
const MARKED: usize = 64;

/// The thread a chat starts with, `--thread`'s or a new one, and what is
/// already kept of it.
#[derive(Debug)]
pub(crate) struct Start {
    pub(super) dir: PathBuf,
    pub(super) id: ThreadId,
    /// The newest entry id the thread's file knows, kept or trimmed.
    last: Option<EntryId>,
    saved: Vec<Entry>,
    unverified: BTreeSet<EntryId>,
    lock: thread::Lock,
    record: Option<Record>,
    writer: file::Writer,
}

impl Start {
    pub(crate) fn fresh(&self) -> bool {
        self.record.is_none() && self.last.is_none()
    }

    /// Reads what thread `id` in `dir` keeps: nothing for a thread not kept
    /// yet. Anything kept that cannot be read is an error, so a thread is
    /// never written over with less than it held.
    pub(crate) fn read(dir: PathBuf, id: ThreadId) -> Result<Self, thread::Error> {
        let lock = thread::Lock::acquire(&dir, &id)?;
        let record = match Record::read(&thread::record_path(&dir, &id)) {
            Ok(record) => Some(record),
            Err(thread::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let writer = file::Writer::open(&dir, &id)?;
        let (contents, unverified) = file::Contents::read_with_replay(writer.path())?;
        let last = contents.last_id();
        Ok(Self {
            dir,
            id,
            last,
            saved: contents.entries,
            unverified,
            lock,
            record,
            writer,
        })
    }
}

/// What the session keeps of its thread on disk.
#[derive(Debug)]
pub(super) struct Keep {
    /// Entries the transcript holds with their output clipped, written
    /// whole before they were: each is written with the saved output.
    clipped: BTreeSet<EntryId>,
    /// When the conversation started, once it has: only then is the thread
    /// kept.
    created_ms: Option<u64>,
    cwd: PathBuf,
    pub(super) dir: PathBuf,
    marked: BTreeSet<EntryId>,
    /// A replayed prompt may need a later reply to identify its saved turn.
    /// Hold only IDs in the bounded transcript until replay ends or they leave it.
    replay_messages: BTreeSet<EntryId>,
    /// Provider history is untrusted until matched to an original entry.
    replaying: bool,
    /// Saved entries still available to match during initial recovery.
    recovery: Vec<Entry>,
    prompts: replay::Cursor,
    unverified: BTreeSet<EntryId>,
    /// Display IDs stay in replay order; writes retain the saved identity.
    recovered: BTreeMap<EntryId, Entry>,
    title: String,
    /// Whether the record is on disk.
    written: bool,
    writer: file::Writer,
}

/// The thread a chat continues or starts, with what is kept of it.
pub(super) struct Opened {
    pub lock: thread::Lock,
    pub has_earlier: bool,
    pub keep: Keep,
    /// The newest entry id the thread's file knows, which new entries
    /// must come after.
    pub last: Option<EntryId>,
    pub thread: Thread,
}

impl Keep {
    /// Opens the thread of `start` for `agent`, continuing its record when
    /// there is one. `load` is the session the chat continues: a thread
    /// whose last segment is that session goes on in it; otherwise `agent`
    /// takes over after the saved entries. Recovered entries are matched
    /// to saved content because agent logs use independent IDs. Missing
    /// entries are kept, even when a record survived an interrupted turn.
    pub(super) fn open(
        start: Start,
        agent: sheprd_chat_protocol::Agent,
        load: Option<&str>,
        replaying: bool,
        entries: &mut [Entry],
        cwd: PathBuf,
    ) -> Opened {
        let Start {
            dir,
            id,
            last,
            saved,
            unverified,
            lock,
            record,
            writer,
        } = start;
        // Agent logs have their own IDs. Match content within this session's
        // segment, then allocate missing history beyond every saved ID.
        let segment = record
            .as_ref()
            .and_then(|record| record.thread.current())
            .filter(|segment| {
                load.is_some() && segment.agent == agent && segment.session.as_deref() == load
            });
        let in_segment = |entry: &Entry| {
            segment.is_some_and(|segment| segment.after.is_none_or(|after| entry.id > after))
        };
        let has_earlier_segment = record.is_some() && saved.iter().any(|entry| !in_segment(entry));
        let mut recovery: Vec<_> = saved.into_iter().filter(in_segment).collect();
        let mut recovered = BTreeMap::new();
        let mut prompts = replay::Cursor::default();
        let mut next = last.map_or(0, |id| id.0);
        if record.is_some() {
            for entry in entries.iter_mut() {
                next = next.saturating_add(1);
                entry.id = EntryId(next);
            }
            let aligned = prompts.align(&recovery, &unverified, entries.iter());
            for entry in entries.iter() {
                if let Some(at) = find_saved(&recovery, &unverified, &aligned, entry) {
                    let saved = recovery.remove(at);
                    recovered.insert(entry.id, saved);
                }
            }
        }
        let min_recovered = recovered.values().map(|saved| saved.id).min();
        let has_earlier = has_earlier_segment
            || (record.is_some()
                && !entries.is_empty()
                && recovery
                    .iter()
                    .any(|saved| min_recovered.is_none_or(|min| saved.id < min)));
        let mut keep = Self {
            clipped: BTreeSet::new(),
            created_ms: None,
            cwd,
            dir,
            marked: entries.iter().map(|entry| entry.id).collect(),
            recovered,
            replay_messages: BTreeSet::new(),
            prompts,
            replaying,
            unverified,
            recovery: if load.is_some() { recovery } else { Vec::new() },
            title: String::new(),
            written: record.is_some(),
            writer,
        };
        let thread = match record {
            Some(record) => {
                let mut thread = record.thread;
                let same = thread.current().is_some_and(|current| {
                    current.agent == agent && load.is_some() && current.session.as_deref() == load
                });
                if !same {
                    thread.switch(agent, last);
                }
                keep.created_ms = Some(record.created_ms);
                keep.title = record.title;
                thread
            }
            None => {
                keep.marked.extend(entries.iter().map(|entry| entry.id));
                if let Some(prompt) = entries.iter().find_map(|entry| match &entry.kind {
                    EntryKind::User { text, .. } => Some(text),
                    _ => None,
                }) {
                    keep.created_ms = Some(now_ms());
                    keep.title = thread::title(prompt);
                }
                Thread::new(id, agent)
            }
        };
        Opened {
            lock,
            has_earlier,
            keep,
            last,
            thread,
        }
    }

    /// Whether the record is on disk, or will be from now on.
    pub(super) fn kept(&self) -> bool {
        self.created_ms.is_some()
    }

    /// Trades the entries kept for matching with those in `other`.
    pub(super) fn swap_entries(&mut self, other: &mut super::shelf::Entries) {
        std::mem::swap(&mut self.recovery, &mut other.recovery);
        std::mem::swap(&mut self.recovered, &mut other.recovered);
    }

    /// Reads the specific saved entries from the kept thread file when kept.
    pub(super) fn read_saved_entries(&mut self, ids: &[EntryId]) -> Option<Vec<Entry>> {
        if !self.kept() {
            return None;
        }
        self.writer.read_entries(ids).ok()
    }

    pub(super) fn saved_id(&self, display_id: EntryId) -> EntryId {
        self.recovered
            .get(&display_id)
            .map_or(display_id, |saved| saved.id)
    }

    fn write_record(&mut self, thread: &Thread) -> Result<(), thread::Error> {
        let Some(created_ms) = self.created_ms else {
            return Ok(());
        };
        Record {
            created_ms,
            cwd: self.cwd.clone(),
            thread: thread.clone(),
            title: self.title.clone(),
            updated_ms: now_ms(),
        }
        .write(&self.dir)?;
        self.written = true;
        Ok(())
    }

    /// Writes the marked entries the transcript still holds.
    fn flush(&mut self, transcript: &Transcript) -> Result<(), thread::Error> {
        if self.marked.is_empty() || !self.kept() {
            return Ok(());
        }
        // A transcript file is never left without the record naming it.
        if !self.written
            && let Some(thread) = &transcript.thread
        {
            self.write_record(thread)?;
        }
        let marked = std::mem::take(&mut self.marked);
        let entries: Vec<_> = marked
            .iter()
            .filter_map(|id| transcript.entry(*id))
            .collect();
        let whole = match self.whole_outputs(&entries) {
            Ok(whole) => whole,
            Err(error) => {
                // Written clipped, they would lose what the file holds.
                self.marked = marked;
                return Err(error);
            }
        };
        let aligned = if self.replaying {
            self.prompts
                .align(&self.recovery, &self.unverified, entries.iter().copied())
        } else {
            BTreeMap::new()
        };
        let mut replayed = BTreeSet::new();
        let entries: Vec<_> = entries
            .into_iter()
            .map(|entry| {
                if !self.recovered.contains_key(&entry.id)
                    && let Some(at) = find_saved(&self.recovery, &self.unverified, &aligned, entry)
                {
                    let saved = self.recovery.remove(at);
                    self.recovered.insert(entry.id, saved);
                }
                let output = whole.get(&entry.id);
                let mut entry = entry.clone();
                if let Some(saved) = self.recovered.get(&entry.id) {
                    merge_recovered(saved, &mut entry);
                } else if self.replaying && matches!(entry.kind, EntryKind::User { .. }) {
                    replayed.insert(entry.id);
                }
                if let (Some(content), EntryKind::Tool(tool)) = (output, &mut entry.kind) {
                    tool.content.clone_from(content);
                }
                entry
            })
            .collect();
        self.writer
            .append_with_replay(&entries.iter().collect::<Vec<_>>(), &replayed)
    }

    /// The saved output of the clipped calls among `entries`, by their id
    /// in the transcript, read from the file only when there are some. A
    /// call matched in recovery is saved under the id it had there.
    fn whole_outputs(
        &mut self,
        entries: &[&Entry],
    ) -> Result<BTreeMap<EntryId, Vec<ToolContent>>, thread::Error> {
        let clipped: BTreeMap<EntryId, EntryId> = entries
            .iter()
            .map(|entry| entry.id)
            .filter(|id| self.clipped.contains(id))
            .map(|id| (self.recovered.get(&id).map_or(id, |saved| saved.id), id))
            .collect();
        if clipped.is_empty() {
            return Ok(BTreeMap::new());
        }
        let ids: Vec<EntryId> = clipped.keys().copied().collect();
        let saved = self.writer.read_entries(&ids)?;
        Ok(saved
            .into_iter()
            .filter_map(|entry| match entry.kind {
                EntryKind::Tool(tool) => Some((*clipped.get(&entry.id)?, tool.content)),
                _ => None,
            })
            .collect())
    }
}

/// Never look past a skipped attachment for an original. A provider can
/// flatten it into a different message. An unverified copy may still be
/// reused to avoid duplicating it on every restart, but stays unverified.
fn find_saved(
    entries: &[Entry],
    unverified: &BTreeSet<EntryId>,
    aligned: &BTreeMap<EntryId, EntryId>,
    entry: &Entry,
) -> Option<usize> {
    if !matches!(entry.kind, EntryKind::User { .. }) {
        return entries.iter().position(|saved| same_entry(saved, entry));
    }
    if let Some(&id) = aligned.get(&entry.id)
        && let Ok(at) = entries.binary_search_by_key(&id, |e| e.id)
        && !entries[..at]
            .iter()
            .any(|e| matches!(e.kind, EntryKind::User { files: 1.., .. }))
    {
        return Some(at);
    }
    if unverified.is_empty() {
        return None;
    }
    entries
        .iter()
        .position(|saved| unverified.contains(&saved.id) && same_entry(saved, entry))
}

/// A call's identity survives history readers omitting live timing and
/// progress metadata. Other entries have no source identity.
fn same_entry(saved: &Entry, recovered: &Entry) -> bool {
    match (&saved.kind, &recovered.kind) {
        // Provider logs can omit our private note. Keep the prompt's
        // stable id, including its withdrawal, across message-only replay.
        (EntryKind::User { .. }, EntryKind::User { note: None, .. }) => {
            super::checkpoint::same_prompt(saved, recovered)
        }
        (EntryKind::Tool(saved), EntryKind::Tool(recovered)) => saved.call_id == recovered.call_id,
        _ => saved.kind == recovered.kind,
    }
}

/// Native logs can reconstruct less than the live tool carried. Retain
/// its rich previews and metadata, adding only new content and progress.
fn merge_recovered(saved: &Entry, entry: &mut Entry) {
    use sheprd_chat_protocol::{ToolKind, ToolStatus};
    entry.id = saved.id;
    if let (EntryKind::User { note: original, .. }, EntryKind::User { note, .. }) =
        (&saved.kind, &mut entry.kind)
    {
        note.clone_from(original);
        return;
    }
    let (EntryKind::Tool(saved), EntryKind::Tool(recovered)) = (&saved.kind, &mut entry.kind)
    else {
        return;
    };
    let mut merged = saved.clone();
    for content in &recovered.content {
        if !merged.content.contains(content) {
            merged.content.push(content.clone());
        }
    }
    for location in &recovered.locations {
        if !merged.locations.contains(location) {
            merged.locations.push(location.clone());
        }
    }
    merged.started_ms = merged.started_ms.or(recovered.started_ms);
    merged.parent = merged.parent.or_else(|| recovered.parent.clone());
    if merged.kind == ToolKind::Other {
        merged.kind = recovered.kind;
    }
    if merged.title.is_empty() {
        merged.title.clone_from(&recovered.title);
    }
    if matches!(merged.status, ToolStatus::Pending)
        || (merged.status == ToolStatus::InProgress
            && matches!(recovered.status, ToolStatus::Completed | ToolStatus::Failed))
    {
        merged.status = recovered.status;
    }
    *recovered = merged;
}

/// The current value of the transcript's model setting.
fn model(transcript: &Transcript) -> Option<&str> {
    match &transcript.option(OptionCategory::Model)?.kind {
        OptionKind::Select { current, .. } => Some(current),
        OptionKind::Toggle { .. } => None,
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Marks the entry `change` made or changed, right after it applied and
    /// before the transcript may drop it for room.
    pub(super) fn keep_mark(&mut self, change: &Change) {
        let Some(keep) = self.keep.as_mut() else {
            return;
        };
        let id = match change {
            Change::Push { entry } | Change::Replace { entry } => entry.id,
            Change::Append { id, .. } => *id,
            _ => return,
        };
        if keep.replaying
            && self.transcript.entry(id).is_some_and(|entry| {
                matches!(
                    entry.kind,
                    EntryKind::User { .. }
                        | EntryKind::Agent { .. }
                        | EntryKind::Turn(_)
                        | EntryKind::Handoff(_)
                )
            })
        {
            keep.replay_messages.insert(id);
            return;
        }
        keep.marked.insert(id);
    }

    /// What `change` did to the thread once every client has it: entries
    /// written when enough wait, the model the agent now runs, and a
    /// failure to keep the thread said.
    pub(super) fn keep_after(&mut self, change: &Change) {
        if self
            .keep
            .as_ref()
            .is_some_and(|keep| keep.marked.len() >= MARKED)
        {
            self.keep_batch();
        }
        if matches!(change, Change::Options { .. }) && !self.lent() {
            let ran = model(&self.transcript)
                .map(str::to_owned)
                .zip(self.transcript.thread.as_mut())
                .is_some_and(|(model, thread)| thread.ran(&model));
            if ran {
                self.thread_changed();
            }
        }
        self.say_keep_failure();
    }

    /// Writes entries the transcript is about to drop before `before`. A
    /// failure is said once the change that drops them is out.
    pub(super) fn keep_before_truncate(&mut self, before: EntryId) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        while let Some(&id) = keep.replay_messages.first().filter(|&&id| id < before) {
            keep.replay_messages.pop_first();
            keep.marked.insert(id);
        }
        self.keep_before_clip(before);
    }

    /// Clipping touches tools only. Leave in-progress replay messages alone.
    pub(super) fn keep_before_clip(&mut self, before: EntryId) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        if keep.marked.first().is_some_and(|id| *id < before)
            && let Err(error) = keep.flush(&self.transcript)
        {
            self.keep_failed(&error);
        }
    }

    /// `change`, about to apply, clips an old call's output (`clipping`),
    /// which the kept thread already holds whole, or updates one clipped
    /// before: new output makes it whole again, and anything else is
    /// written with the saved output. Dropped entries are forgotten.
    pub(super) fn keep_clipping(&mut self, change: &Change, clipping: bool) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        let entry = match change {
            Change::Replace { entry } => entry,
            Change::Truncate { before } => {
                keep.clipped = keep.clipped.split_off(before);
                keep.recovered = keep.recovered.split_off(before);
                return;
            }
            _ => return,
        };
        if clipping {
            keep.clipped.insert(entry.id);
            return;
        }
        fn content(entry: &Entry) -> Option<&Vec<ToolContent>> {
            match &entry.kind {
                EntryKind::Tool(tool) => Some(&tool.content),
                _ => None,
            }
        }
        let same = self
            .transcript
            .entry(entry.id)
            .is_some_and(|old| content(old) == content(entry));
        if !same {
            keep.clipped.remove(&entry.id);
        }
    }

    /// Writes every marked entry now.
    pub(super) fn keep_entries(&mut self) {
        if let Some(keep) = &mut self.keep {
            keep.marked.append(&mut keep.replay_messages);
        }
        self.keep_batch();
    }

    /// Neither the batch size nor a history read ends a provider replay.
    fn keep_batch(&mut self) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        if let Err(error) = keep.flush(&self.transcript) {
            self.keep_failed(&error);
            self.say_keep_failure();
        }
    }

    /// The conversation as the thread's file keeps it, every marked entry
    /// written first; `None` when the thread is not kept or does not read.
    pub(super) fn kept_conversation(&mut self) -> Option<file::Contents> {
        self.keep_entries();
        let keep = self.keep.as_ref().filter(|keep| keep.kept())?;
        file::Contents::read(keep.writer.path()).ok()
    }

    /// Until the provider finishes replaying, we cannot tell which saved rows
    /// the client already sees. A zero cursor is just a reconnect barrier.
    pub(super) fn wait_for_replay(&self, before: EntryId) -> bool {
        before.0 != 0
            && self.transcript.status == Status::Starting
            && self
                .keep
                .as_ref()
                .is_some_and(|keep| keep.replaying && !keep.recovery.is_empty())
    }

    pub(super) fn defer_history(&mut self, conn: ConnId, id: CommandId, command: Command) {
        // Clients normally have one page and one outline in flight.
        const MAX_READS: usize = 4;
        let Some(subscriber) = self.subscribers.iter_mut().find(|s| s.conn == conn) else {
            return;
        };
        let reads = &mut subscriber.history_reads;
        if reads.iter().any(|(pending, _)| *pending == id) {
            return;
        }
        if reads.len() >= MAX_READS {
            return self.send_to(
                conn,
                ServerMessage::Ack {
                    id,
                    rejected: Some(Rejection::NotReady),
                },
            );
        }
        reads.push((id, command));
    }

    pub(super) fn finish_history_reads(&mut self, result: Result<(), Rejection>) {
        // Sending a page can detach a slow subscriber. Take the requests out
        // first and recheck guest access through the usual command path.
        let pending: Vec<_> = self
            .subscribers
            .iter_mut()
            .filter(|s| !s.history_reads.is_empty())
            .map(|s| (s.conn, std::mem::take(&mut s.history_reads)))
            .collect();
        for (conn, reads) in pending {
            for (id, command) in reads {
                match result {
                    Ok(()) => self.command(conn, id, command),
                    Err(reason) => self.send_to(
                        conn,
                        ServerMessage::Ack {
                            id,
                            rejected: Some(reason),
                        },
                    ),
                }
            }
        }
    }

    /// Where entries older than `before`, which a client holds, lie in the
    /// thread's file, and the ids there to leave out: those the transcript
    /// shows, recovered ones under the id they were saved with.
    fn older_on_disk(&self, before: EntryId) -> (EntryId, BTreeSet<EntryId>) {
        let live_ids: BTreeSet<EntryId> = self
            .transcript
            .entries
            .iter()
            .map(|entry| entry.id)
            .collect();
        let mut start = before;
        let mut exclude = live_ids.clone();
        for (display, saved) in self.keep.iter().flat_map(|keep| &keep.recovered) {
            if live_ids.contains(display) {
                exclude.insert(saved.id);
                if *display >= before {
                    start = start.min(saved.id);
                }
            }
        }
        (start, exclude)
    }

    /// Serves one page of older entries strictly before `before` from both the
    /// in-memory transcript (for slim-tail clients) and the kept thread file,
    /// directly to `conn`.
    pub(super) fn load_history(
        &mut self,
        conn: ConnId,
        id: CommandId,
        before: EntryId,
        limit: u32,
    ) {
        let lazy_media = self.subscriber_lazy_media(conn);
        let cap = if limit == 0 {
            thread::MAX_HISTORY_PAGE_ENTRIES
        } else {
            (limit as usize).min(thread::MAX_HISTORY_PAGE_ENTRIES)
        };
        let mem = super::media::page_memory(&self.transcript.entries, before, limit, lazy_media);
        let mut entries = mem.entries;
        let mut has_more = mem.has_more;
        let mut trimmed = false;
        let mut disk_entries = Vec::new();

        if !has_more {
            self.keep_batch();
            let disk_before = entries.first().map_or(before, |entry| entry.id);
            let remaining_cap = cap.saturating_sub(entries.len());
            let remaining_text = thread::MAX_HISTORY_PAGE_BYTES.saturating_sub(mem.text_bytes);
            let remaining_media = thread::MAX_HISTORY_PAGE_MEDIA.saturating_sub(mem.media_bytes);
            let (start, exclude) = self.older_on_disk(disk_before);
            let query_limit = if remaining_cap == 0 { 1 } else { remaining_cap };

            let disk_page = match self.keep.as_mut().filter(|keep| keep.kept()) {
                Some(keep) => keep
                    .writer
                    .page_before(start, query_limit, &exclude)
                    .unwrap_or_else(|_| thread::HistoryPage {
                        entries: Vec::new(),
                        has_more: false,
                        trimmed: true,
                    }),
                None => thread::HistoryPage {
                    entries: Vec::new(),
                    has_more: false,
                    trimmed: self.transcript.truncated,
                },
            };

            if remaining_cap == 0 {
                has_more = !disk_page.entries.is_empty() || disk_page.has_more;
                trimmed = !has_more && disk_page.trimmed;
            } else if entries.is_empty() {
                disk_entries = disk_page.entries;
                has_more = disk_page.has_more;
                trimmed = disk_page.trimmed;
            } else {
                let mut taken_disk = Vec::new();
                let mut used_text = 0usize;
                let mut used_media = 0usize;
                let mut disk_overflow = false;
                for entry in disk_page.entries.into_iter().rev() {
                    let entry_text = super::entry_size(&entry);
                    let entry_media = if lazy_media {
                        0
                    } else {
                        super::entry_media(&entry)
                    };
                    if used_text.saturating_add(entry_text) > remaining_text
                        || used_media.saturating_add(entry_media) > remaining_media
                    {
                        disk_overflow = true;
                        break;
                    }
                    used_text = used_text.saturating_add(entry_text);
                    used_media = used_media.saturating_add(entry_media);
                    taken_disk.push(entry);
                }
                taken_disk.reverse();
                disk_entries = taken_disk;
                has_more = disk_overflow || disk_page.has_more;
                trimmed = !has_more && disk_page.trimmed;
            }
        }

        if lazy_media {
            for entry in &mut disk_entries {
                let disk_id = entry.id;
                self.media.strip_entry(entry, Some(disk_id));
            }
            for entry in &mut entries {
                self.media.strip_entry(entry, None);
            }
        }
        if !disk_entries.is_empty() {
            disk_entries.append(&mut entries);
            entries = disk_entries;
        }
        self.advance_subscriber_floor(conn, entries.first().map(|entry| entry.id), has_more);
        self.send_to(
            conn,
            ServerMessage::History {
                id,
                entries,
                has_more,
                trimmed,
            },
        );
    }

    /// Names every prompt strictly before `before` in the kept thread file,
    /// directly to `conn`: none for a thread not kept or that does not read.
    pub(super) fn load_outline(&mut self, conn: ConnId, id: CommandId, before: EntryId) {
        self.keep_batch();
        let (start, exclude) = self.older_on_disk(before);
        let (turns, gap) = self
            .keep
            .as_mut()
            .filter(|keep| keep.kept())
            .and_then(|keep| {
                keep.writer
                    .outline_before_with_briefs(start, &exclude, |text| {
                        self.briefs.lookup(text).is_some()
                    })
                    .ok()
            })
            .unwrap_or_default();
        self.send_to(conn, ServerMessage::Outline { id, turns, gap });
    }

    /// Drop only the acknowledged move after flushing the completed turn.
    pub(super) fn finish_arrival(&mut self, job: uuid::Uuid) {
        use sheprd_chat_protocol::continuation::{self, Fence};
        if let (Some(keep), Some(thread)) = (&self.keep, &self.transcript.thread)
            && let Err(error) = continuation::read(&keep.dir, thread.id).and_then(|fence| {
                if matches!(fence, Some(Fence::Arrived { job: pending, .. }) if pending == job) {
                    continuation::store(&keep.dir, thread.id, None)?;
                }
                Ok(())
            })
        {
            self.keep_failed(&error);
            self.say_keep_failure();
        }
    }

    /// The first prompt, `shown`, reached the agent: the thread is kept from
    /// now on, titled by it.
    pub(super) fn keep_started(&mut self, shown: &str) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        if keep.kept() {
            return;
        }
        keep.created_ms = Some(now_ms());
        keep.title = thread::title(shown);
        self.thread_changed();
    }

    /// Called after keep_opened flushes the last entries of the replay.
    pub(super) fn restored_entries(&self) -> BTreeMap<EntryId, EntryId> {
        self.keep
            .iter()
            .flat_map(|keep| &keep.recovered)
            .filter(|(display, saved)| **display != saved.id)
            .map(|(display, saved)| (saved.id, *display))
            .collect()
    }

    /// Another program of this chat wrote what was matched in recovery
    /// whole: only what changes since is written again.
    pub(super) fn keep_recovered(&mut self) {
        if let Some(keep) = &mut self.keep {
            keep.replaying = false;
            let recovered = &keep.recovered;
            keep.marked.retain(|id| !recovered.contains_key(id));
        }
    }

    pub(super) fn restore_stopped_turn(&mut self) {
        if self.thread.withdrawals.pending
            && !self.thread.replaying()
            && let Some(keep) = &self.keep
            && let Some(summary) = super::checkpoint::matching_stop(
                keep.recovery.iter().chain(keep.recovered.values()),
                &self.transcript.entries,
            )
        {
            let change = self.projector.turn(summary);
            self.emit(change);
        }
    }

    /// The session continued or opened: entries from now on are new.
    pub(super) fn keep_opened(&mut self, session: &str) {
        self.save_creator(session);
        if !self.briefs.children.worktrees().is_empty() {
            self.save_worktrees();
        }
        self.keep_entries();
        if let Some(keep) = &mut self.keep {
            keep.replaying = false;
            keep.recovery.clear();
            keep.unverified.clear();
        }
        if let Some(thread) = &mut self.transcript.thread {
            if self.thread.withdrawals.pending || self.thread.withdrawals.has_history() {
                thread.withdrawals = Some(self.thread.withdrawals.clone());
            }
            thread.opened(session);
            self.thread_changed();
        }
    }

    /// `agent` takes over the thread after the transcript's newest entry.
    pub(super) fn keep_switched(&mut self, agent: sheprd_chat_protocol::Agent) {
        self.keep_entries();
        let last = self.transcript.last_entry_id();
        if let Some(thread) = &mut self.transcript.thread {
            thread.switch(agent, last);
        }
        if let Some(keep) = &mut self.keep {
            keep.replaying = false;
            keep.recovery.clear();
            keep.unverified.clear();
        }
    }

    /// Notes in the thread's record what the chat's own agent has yet to
    /// hear, so a restart does not lose it; `true` when that changed.
    pub(super) fn note_unheard(&mut self) -> bool {
        let unheard = self.once_unheard().or_else(|| self.thread.unheard_after());
        match &mut self.transcript.thread {
            Some(thread) if thread.unheard_after != unheard => {
                thread.unheard_after = unheard;
                true
            }
            _ => false,
        }
    }

    pub(super) fn sync_unheard(&mut self) {
        if self.note_unheard() {
            self.thread_changed();
        }
    }

    pub(super) fn sync_withdrawals(&mut self) {
        if let Some(thread) = &mut self.transcript.thread
            && (thread.withdrawals.is_some()
                || self.thread.withdrawals.pending
                || self.thread.withdrawals.has_history())
            && thread.withdrawals.as_ref() != Some(&self.thread.withdrawals)
        {
            thread.withdrawals = Some(self.thread.withdrawals.clone());
            self.thread_changed();
        }
    }

    /// The thread's segments changed: clients and the record hear of it.
    pub(super) fn thread_changed(&mut self) {
        let Some(thread) = self.transcript.thread.clone() else {
            return;
        };
        if let Some(keep) = &mut self.keep
            && let Err(error) = keep.write_record(&thread)
        {
            self.keep_failed(&error);
        }
        self.emit(Change::Thread { thread });
    }

    /// Transcript writes stop independently of the turn journal.
    fn keep_failed(&mut self, error: &thread::Error) {
        if self.keep.take().is_some() {
            self.keep_failure = Some(format!(
                "This conversation can no longer be kept as a thread: {error}"
            ));
        }
    }

    fn say_keep_failure(&mut self) {
        if let Some(text) = self.keep_failure.take() {
            self.notice(sheprd_chat_protocol::NoticeLevel::Warning, text);
        }
    }
}
