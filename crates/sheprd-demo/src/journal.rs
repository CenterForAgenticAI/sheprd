//! What the person's actions would have done, kept instead of done: the
//! demo's version of ActionMailer's test deliveries.

use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Entries kept in memory; the file keeps every one.
pub const MAX_ENTRIES: usize = 10_000;
/// The longest text an entry keeps, in bytes.
pub const MAX_TEXT: usize = 4096;

/// The kind of effect a request would have had.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// A program started in a new terminal.
    Run,
    /// Text pasted into a program and submitted.
    Send,
    /// Keys pressed in a terminal.
    Keys,
    /// A terminal's program killed.
    Kill,
    /// A terminal's labels changed.
    Label,
    /// The shared workspaces and tabs written.
    Layout,
    /// A permission request answered.
    Answer,
    /// A running turn stopped.
    Cancel,
    /// A chat's setting changed: its mode, model, or auto-accept.
    Setting,
    /// A process signalled: stopped, paused, or resumed.
    Signal,
    /// A pull request mutation (merge, approve, comment, create).
    PrAction,
    /// An issue mutation.
    IssueAction,
    /// A Beads task claim, release, or delete.
    BeadsAction,
    /// An automation approve, pause, resume, run-now, start, or stop.
    AutomationAction,
    /// A Git fetch or branch operation.
    GitFetch,
}

impl Effect {
    pub const ALL: [Self; 15] = [
        Self::Run,
        Self::Send,
        Self::Keys,
        Self::Kill,
        Self::Label,
        Self::Layout,
        Self::Answer,
        Self::Cancel,
        Self::Setting,
        Self::Signal,
        Self::PrAction,
        Self::IssueAction,
        Self::BeadsAction,
        Self::AutomationAction,
        Self::GitFetch,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Send => "send",
            Self::Keys => "keys",
            Self::Kill => "kill",
            Self::Label => "label",
            Self::Layout => "layout",
            Self::Answer => "answer",
            Self::Cancel => "cancel",
            Self::Setting => "setting",
            Self::Signal => "signal",
            Self::PrAction => "pr_action",
            Self::IssueAction => "issue_action",
            Self::BeadsAction => "beads_action",
            Self::AutomationAction => "automation_action",
            Self::GitFetch => "git_fetch",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|effect| effect.name().eq_ignore_ascii_case(name))
    }
}

/// One recorded effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    pub effect: Effect,
    /// The host the request went to.
    pub host: String,
    /// The terminal it named, when it named one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    /// What it would have done, in a sentence.
    pub detail: String,
}

/// The shared record; clones see the same entries.
#[derive(Clone, Default)]
pub struct Journal {
    inner: Arc<Mutex<Inner>>,
    revision: Arc<AtomicU64>,
}

#[derive(Default)]
struct Inner {
    entries: VecDeque<Entry>,
    file: Option<BufWriter<File>>,
}

impl Journal {
    /// A journal that also appends each entry to `path` as a JSON line.
    pub fn to_file(path: &Path) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        let journal = Self::default();
        journal.lock().file = Some(BufWriter::new(file));
        Ok(journal)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Monotonic counter incremented whenever an entry is recorded, so UI
    /// views can detect updates without cloning the whole ring.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Records that a request to `host` would have had `effect`.
    pub fn record(&self, effect: Effect, host: &str, terminal: Option<&str>, detail: String) {
        let entry = Entry {
            at: now_ms(),
            effect,
            host: host.to_owned(),
            terminal: terminal.map(str::to_owned),
            detail: clip(detail),
        };
        tracing::debug!(?effect, host, terminal, "Demo journal entry");
        let mut inner = self.lock();
        if let Some(file) = &mut inner.file {
            let written = serde_json::to_writer(&mut *file, &entry)
                .map_err(std::io::Error::from)
                .and_then(|()| file.write_all(b"\n"))
                .and_then(|()| file.flush());
            if let Err(error) = written {
                tracing::warn!(%error, "Could not write the demo journal");
            }
        }
        if inner.entries.len() == MAX_ENTRIES {
            inner.entries.pop_front();
        }
        inner.entries.push_back(entry);
        self.revision.fetch_add(1, Ordering::AcqRel);
    }

    /// Every entry still in memory, oldest first.
    pub fn deliveries(&self) -> Vec<Entry> {
        self.lock().entries.iter().cloned().collect()
    }

    /// Entries matching `effect`, oldest first.
    pub fn deliveries_of(&self, effect: Effect) -> Vec<Entry> {
        self.lock()
            .entries
            .iter()
            .filter(|entry| entry.effect == effect)
            .cloned()
            .collect()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// `text` cut to [`MAX_TEXT`] bytes on a character boundary.
fn clip(mut text: String) -> String {
    if text.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    text
}
