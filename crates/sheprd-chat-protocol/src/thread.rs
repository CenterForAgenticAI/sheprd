//! A thread: one conversation that keeps its id and its transcript while
//! the agent holding it changes underneath (`docs/threads-plan.md`).
//!
//! A thread is a list of **segments**, one per agent session that held the
//! conversation, oldest first. The chat program keeps a [`Record`] of it in
//! [`threads_dir`] once a prompt reached an agent, and appends every entry
//! to the thread's own transcript file ([`file`]) beside it. Both outlive
//! the program: a thread is kept until it is deleted, not only when its chat
//! was killed, as a restore record is.

pub mod continuation;
mod error;
pub mod file;
mod index;
pub mod page;
pub mod read;
pub mod transfer;

pub use error::Error;
pub use page::{
    HistoryPage, MAX_HISTORY_PAGE_BYTES, MAX_HISTORY_PAGE_ENTRIES, MAX_HISTORY_PAGE_MEDIA,
};

use std::{
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Agent, EntryId};

/// The record format this program writes and reads.
pub const VERSION: u32 = 1;
/// The most segments a thread keeps; past it the oldest two fold into one.
pub const MAX_SEGMENTS: usize = 64;
/// Recent native boundaries kept in a thread record.
pub const MAX_CODEX_POINTS: usize = 32;
/// The longest model name a segment keeps.
pub const MAX_MODEL: usize = 200;
/// The longest title a record keeps, in bytes.
pub const MAX_TITLE: usize = 200;
/// The most bytes a record may hold: 64 full segments fit.
pub const MAX_RECORD_SIZE: u64 = 64 * 1024;

const RECORD_EXTENSION: &str = "json";
const TRANSCRIPT_EXTENSION: &str = "jsonl";

/// A thread's identity, kept across agents, restarts, and restores.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThreadId(Uuid);

impl ThreadId {
    pub fn random() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for ThreadId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.hyphenated().fmt(formatter)
    }
}

impl FromStr for ThreadId {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        Uuid::parse_str(text).map(Self).map_err(|_| Error::Id)
    }
}

/// The conversation of the chat that started another one.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CreatorThread {
    pub id: ThreadId,
    /// Its [`Record::title`], to name it by once it is closed; `None` when
    /// this computer keeps no record of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// One agent session that held the conversation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// The last entry before this agent took over; `None` when it held the
    /// conversation from its start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<EntryId>,
    pub agent: Agent,
    /// The model it last ran, as its setting names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Its own session id, once the session opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

impl Segment {
    pub fn new(agent: Agent, after: Option<EntryId>) -> Self {
        Self {
            after,
            agent,
            model: None,
            session: None,
        }
    }
}

/// A confirmed Stop remains part of the conversation even after the
/// current provider has received the one-shot withdrawal instruction.
/// Only entry ids travel with a move, never the original prompt notes.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Withdrawals {
    // Flattened in checkpoints and handovers to preserve the original
    // one-shot flag written by earlier versions.
    #[serde(default, rename = "withdrawn")]
    pub pending: bool,
    /// Some stopped requests could not travel with this history. Keep
    /// their commit restriction without sharing private or oversized text.
    #[serde(
        default,
        rename = "withdrawn_omitted",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub(crate) omitted: bool,
    #[serde(
        default,
        rename = "withdrawn_prompts",
        skip_serializing_if = "std::collections::BTreeSet::is_empty"
    )]
    prompts: std::collections::BTreeSet<EntryId>,
}

impl Withdrawals {
    const LIMIT: usize = 64;

    pub fn record(&mut self, prompt: Option<EntryId>) {
        self.pending = true;
        self.omitted |= prompt.is_none();
        self.prompts.extend(prompt);
        if self.prompts.len() > Self::LIMIT {
            self.omitted = true;
            self.prompts.pop_first();
        }
    }

    pub fn contains(&self, id: EntryId) -> bool {
        self.prompts.contains(&id)
    }

    pub fn has_history(&self) -> bool {
        self.omitted || !self.prompts.is_empty()
    }

    pub fn latest(&self) -> Option<EntryId> {
        self.prompts.last().copied()
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.prompts.len() > Self::LIMIT {
            return Err(Error::Size);
        }
        Ok(())
    }

    /// Remap only prompts present in the new history. An omitted prompt
    /// must never match a future entry which happens to reuse its id.
    pub fn remap(&self, ids: impl Iterator<Item = (EntryId, EntryId)>) -> Self {
        if self.prompts.is_empty() {
            return self.clone();
        }
        let prompts: std::collections::BTreeSet<_> = ids
            .filter_map(|(old, new)| self.contains(old).then_some(new))
            .take(Self::LIMIT)
            .collect();
        Self {
            pending: self.pending,
            omitted: self.omitted || prompts.len() < self.prompts.len(),
            prompts,
        }
    }
}

/// A thread as clients see it: its id, and where each agent began.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    /// Absent on older records, which kept only a local journal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawals: Option<Withdrawals>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<continuation::Parent>,
    /// Last entry whose original provider has been folded away. Legacy
    /// records at the segment cap lack this and have an uncertain first segment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributed_after: Option<EntryId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub codex_points: Vec<continuation::CodexPoint>,
    pub id: ThreadId,
    /// Oldest first; never empty in a thread a program sent.
    pub segments: Vec<Segment>,
    /// The title its agent last gave the chat's space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_title: Option<crate::SpaceTitle>,
    /// The last entry the current segment's session knows, 0 for none, while
    /// it has yet to be told what followed. Lets a chat started again tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unheard_after: Option<EntryId>,
}

impl Thread {
    /// A thread `agent` starts.
    pub fn new(id: ThreadId, agent: Agent) -> Self {
        Self {
            id,
            withdrawals: None,
            parent: None,
            attributed_after: None,
            codex_points: Vec::new(),
            segments: vec![Segment::new(agent, None)],
            space_title: None,
            unheard_after: None,
        }
    }

    /// The segment holding the conversation now.
    pub fn current(&self) -> Option<&Segment> {
        self.segments.last()
    }

    pub fn current_mut(&mut self) -> Option<&mut Segment> {
        self.segments.last_mut()
    }

    /// `agent` takes over after entry `after`. Past [`MAX_SEGMENTS`], the
    /// oldest two segments fold into one: the second, from where the first
    /// began.
    pub fn switch(&mut self, agent: Agent, after: Option<EntryId>) {
        self.unheard_after = None;
        self.segments.push(Segment::new(agent, after));
        if self.segments.len() == MAX_SEGMENTS {
            self.attributed_after = Some(EntryId(0));
        }
        while self.segments.len() > MAX_SEGMENTS {
            let oldest = self.segments.remove(0);
            if let Some(next) = self.segments.first_mut() {
                self.attributed_after = next.after.or(self.attributed_after);
                next.after = oldest.after;
            }
        }
    }

    /// The agent and session a later start of the chat continues. While
    /// another agent answers one prompt, these stay the chat's own.
    pub fn continues(&self) -> Option<(Agent, &str)> {
        let current = self.current()?;
        Some((current.agent, current.session.as_deref()?))
    }

    /// Records the session the current segment opened.
    pub fn opened(&mut self, session: &str) {
        if let Some(current) = self.current_mut() {
            current.session =
                crate::restore::session_id_is_plain(session).then(|| session.to_owned());
        }
    }

    /// Records the model the current segment runs now; `true` when it
    /// changed.
    pub fn ran(&mut self, model: &str) -> bool {
        let model = cut(model, MAX_MODEL);
        match self.current_mut() {
            Some(current) if current.model.as_deref() != Some(model) => {
                current.model = Some(model.to_owned());
                true
            }
            _ => false,
        }
    }

    /// Checks what a thread from elsewhere holds: at least one and at most
    /// [`MAX_SEGMENTS`] segments, plain session ids, and short model names.
    pub fn validate(&self) -> Result<(), Error> {
        if let Some(state) = &self.withdrawals {
            state.validate()?;
        }
        if self.codex_points.len() > MAX_CODEX_POINTS {
            return Err(Error::Size);
        }
        if self.segments.is_empty() || self.segments.len() > MAX_SEGMENTS {
            return Err(Error::Segments);
        }
        for segment in &self.segments {
            if segment
                .session
                .as_deref()
                .is_some_and(|session| !crate::restore::session_id_is_plain(session))
            {
                return Err(Error::Session);
            }
            if segment
                .model
                .as_deref()
                .is_some_and(|model| model.len() > MAX_MODEL)
            {
                return Err(Error::Model);
            }
        }
        Ok(())
    }
}

/// What the chat program keeps of a thread beside its transcript file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    /// When the thread's first prompt was sent (Unix milliseconds).
    pub created_ms: u64,
    /// The folder the thread's agents work in, canonical.
    pub cwd: PathBuf,
    pub thread: Thread,
    /// The first line of the thread's first prompt, cut to [`MAX_TITLE`].
    pub title: String,
    /// When the record was last written (Unix milliseconds).
    pub updated_ms: u64,
}

/// The record as it is stored; [`Record`] is what a valid one reads as.
#[derive(Deserialize, Serialize)]
struct Stored {
    created_ms: u64,
    cwd: PathBuf,
    thread: Thread,
    title: String,
    updated_ms: u64,
    version: u32,
}

impl From<&Record> for Stored {
    fn from(record: &Record) -> Self {
        Self {
            created_ms: record.created_ms,
            cwd: record.cwd.clone(),
            thread: record.thread.clone(),
            title: record.title.clone(),
            updated_ms: record.updated_ms,
            version: VERSION,
        }
    }
}

impl TryFrom<Stored> for Record {
    type Error = Error;

    fn try_from(stored: Stored) -> Result<Self, Error> {
        if stored.version != VERSION {
            return Err(Error::Version(stored.version));
        }
        let record = Self {
            created_ms: stored.created_ms,
            cwd: stored.cwd,
            thread: stored.thread,
            title: stored.title,
            updated_ms: stored.updated_ms,
        };
        record.validate()?;
        Ok(record)
    }
}

impl Record {
    pub fn validate(&self) -> Result<(), Error> {
        self.thread.validate()?;
        if !self.cwd.is_absolute() {
            return Err(Error::Path);
        }
        if self.title.len() > MAX_TITLE {
            return Err(Error::Title);
        }
        Ok(())
    }

    /// Writes the record into `dir`, replacing the thread's earlier one in
    /// a single rename, readable only by this user.
    pub fn write(&self, dir: &Path) -> Result<(), Error> {
        self.validate()?;
        let bytes = serde_json::to_vec(&Stored::from(self))?;
        if bytes.len() as u64 > MAX_RECORD_SIZE {
            return Err(Error::Size);
        }
        Ok(crate::private::write(
            dir,
            &record_path(dir, &self.thread.id),
            &bytes,
        )?)
    }

    /// Reads the record at `path`, at most [`MAX_RECORD_SIZE`] bytes.
    pub fn read(path: &Path) -> Result<Self, Error> {
        let bytes = crate::private::read_up_to(path, MAX_RECORD_SIZE)?;
        if bytes.len() as u64 > MAX_RECORD_SIZE {
            return Err(Error::Size);
        }
        Record::try_from(serde_json::from_slice::<Stored>(&bytes)?)
    }
}

/// Exclusive ownership of a thread's record and transcript. The separate
/// lock file is never renamed or removed, so atomic rewrites cannot release
/// ownership or let another process lock a different inode.
#[derive(Debug)]
pub struct Lock {
    file: std::fs::File,
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Explicitly unlock before closing so a concurrently forked child that
        // briefly holds a duplicated descriptor before `exec` cannot keep the
        // `flock` alive past this owner's drop.
        let _ = self.file.unlock();
    }
}

impl Lock {
    pub fn acquire(dir: &Path, id: &ThreadId) -> Result<Self, Error> {
        crate::private::create_dir(dir)?;
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(dir.join(format!("{id}.lock")))?;
        file.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => Error::Locked,
            std::fs::TryLockError::Error(error) => Error::Io(error),
        })?;
        Ok(Self { file })
    }
}

/// A thread's title from its first prompt: the first line with text, cut
/// to [`MAX_TITLE`] bytes on a character boundary.
pub fn title(prompt: &str) -> String {
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    cut(line, MAX_TITLE).to_owned()
}

fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The private directory thread records and transcript files live in:
/// `threads` beside the chat sockets of [`crate::endpoint_dir`], apart from
/// restore records, which come and go with their panes.
pub fn threads_dir() -> Option<PathBuf> {
    threads_dir_with(|name| std::env::var_os(name))
}

/// [`threads_dir`] with the environment supplied, for tests.
pub fn threads_dir_with(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    Some(crate::restore::restore_dir_with(var)?.with_file_name("threads"))
}

pub fn record_path(dir: &Path, id: &ThreadId) -> PathBuf {
    dir.join(format!("{id}.{RECORD_EXTENSION}"))
}

/// Where the thread's transcript file lives ([`file`]).
pub fn transcript_path(dir: &Path, id: &ThreadId) -> PathBuf {
    dir.join(format!("{id}.{TRANSCRIPT_EXTENSION}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
