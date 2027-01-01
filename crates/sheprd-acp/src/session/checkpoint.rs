//! Private host-side history for a provider which resumes but does not replay.
//! Keeps display history and the role in effect at its start. Loading the agent still has
//! to succeed before any of it is offered to the newly attached clients.
use super::{Session, Update};
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{
    Agent, Change, Entry, EntryKind, MAX_FRAME_SIZE, PullRequest, Transcript, TurnEnd, TurnSummary,
    thread::Withdrawals,
};
use std::{
    fs::File,
    io::Read as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

// A full checkpoint shares the chat's frame bound. Prune by session so
// streaming a large tool call does not accumulate historical snapshots.
const MAX_FILES: usize = 64;
const INTERVAL: Duration = Duration::from_secs(2);

#[derive(Deserialize, Serialize)]
struct Saved {
    version: u8,
    #[serde(flatten)]
    withdrawals: Withdrawals,
    #[serde(default)]
    identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role_before: Option<String>,
    entries: Vec<Entry>,
    pull_requests: Vec<PullRequest>,
    truncated: bool,
}

impl Saved {
    fn read(path: &Path) -> Option<Self> {
        let mut bytes = Vec::new();
        File::open(path)
            .ok()?
            .take(MAX_FRAME_SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_FRAME_SIZE {
            return None;
        }
        let saved: Self = serde_json::from_slice(&bytes).ok()?;
        let name = path.file_name()?.to_str()?;
        // Early v1 checkpoints stored the identity only in their filename.
        (saved.version == 1
            && saved.identity.as_deref().is_none_or(|id| id == name)
            && super::keep_from(&saved.entries) == 0
            && saved.withdrawals.validate().is_ok()
            && saved.pull_requests.len() <= sheprd_chat_protocol::MAX_PULL_REQUESTS)
            .then_some(saved)
    }

    fn write(self, path: &Path) -> anyhow::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        if !path.exists() {
            crate::briefs::prune(dir, path, MAX_FILES);
        }
        let bytes = serde_json::to_vec(&self)?;
        anyhow::ensure!(
            bytes.len() <= MAX_FRAME_SIZE,
            "conversation exceeds its snapshot limit"
        );
        sheprd_chat_protocol::restore::write_private(dir, path, &bytes)?;
        Ok(())
    }
}

type Pending = Arc<Mutex<Option<(PathBuf, Saved)>>>;

pub(super) struct Checkpoint {
    dir: PathBuf,
    path: Option<PathBuf>,
    role_before: Option<String>,
    dirty: bool,
    last: Option<Instant>,
    pending: Pending,
    wake: Option<mpsc::SyncSender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Checkpoint {
    fn new(dir: PathBuf) -> std::io::Result<Self> {
        let pending = Pending::default();
        let slot = pending.clone();
        let (wake, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("acp-save-history".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    let item = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if let Some((path, saved)) = item
                        && let Err(error) = saved.write(&path)
                    {
                        eprintln!("sheprd-acp: could not save conversation: {error:#}");
                    }
                }
            })?;
        Ok(Self {
            dir,
            path: None,
            role_before: None,
            dirty: false,
            last: None,
            pending,
            wake: Some(wake),
            worker: Some(worker),
        })
    }

    pub(super) fn before_truncate(&mut self, dropped: &[Entry]) {
        if let Some(note) = crate::context::checkpoint_role(dropped) {
            self.role_before = Some(note);
        }
    }

    pub(super) fn role_before(&self) -> Option<&str> {
        self.role_before.as_deref()
    }

    pub(super) fn changed(&mut self, change: &Change) {
        self.dirty |= matches!(
            change,
            Change::Push { .. }
                | Change::Append { .. }
                | Change::Replace { .. }
                | Change::Truncate { .. }
                | Change::PullRequest { .. }
        );
    }

    fn save(
        &mut self,
        transcript: &Transcript,
        withdrawals: &Withdrawals,
        keep: Option<&super::keep::Keep>,
        force: bool,
    ) {
        let Some(path) = &self.path else { return };
        if !self.dirty || (!force && self.last.is_some_and(|last| last.elapsed() < INTERVAL)) {
            return;
        }
        let Some(identity) = path.file_name().and_then(|name| name.to_str()) else {
            return;
        };
        // The next load places its own divider after the recovered history.
        let divider = transcript.session.as_ref().and_then(|s| s.continued);
        let saved = Saved {
            version: 1,
            withdrawals: withdrawals.remap(
                transcript
                    .entries
                    .iter()
                    .map(|e| (keep.map_or(e.id, |k| k.saved_id(e.id)), e.id)),
            ),
            identity: Some(identity.to_owned()),
            role_before: self.role_before.clone(),
            entries: transcript
                .entries
                .iter()
                .filter(|entry| Some(entry.id) != divider)
                .cloned()
                .collect(),
            pull_requests: transcript.pull_requests.clone(),
            truncated: transcript.truncated,
        };
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some((path.clone(), saved));
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
        self.last = Some(Instant::now());
        self.dirty = false;
    }
}

impl Drop for Checkpoint {
    fn drop(&mut self) {
        self.wake.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn key(agent: Agent, cwd: &Path, session: &str) -> Option<String> {
    if !sheprd_chat_protocol::restore::session_id_is_plain(session) {
        return None;
    }
    let directories: Vec<_> = sheprd_client::herdr::AgentKind::parse(agent.name())
        .into_iter()
        .flat_map(sheprd_client::herdr::sessions::environment_keys)
        .map(|key| (*key, std::env::var(key).ok()))
        .collect();
    let identity = serde_json::to_vec(&(agent, cwd, session, directories)).ok()?;
    Some(format!(
        "{}.json",
        uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_URL, &identity)
    ))
}

impl<R: FnMut(Update)> Session<R> {
    pub(crate) fn keep_history(&mut self, dir: PathBuf) {
        match Checkpoint::new(dir) {
            Ok(checkpoint) => self.checkpoint = Some(checkpoint),
            Err(error) => eprintln!("sheprd-acp: could not start conversation writer: {error}"),
        }
    }

    pub(super) fn save_history(&mut self, force: bool) {
        if self.ready
            && let Some(checkpoint) = &mut self.checkpoint
        {
            checkpoint.save(
                &self.transcript,
                &self.thread.withdrawals,
                self.keep.as_ref(),
                force || self.turn.is_none(),
            );
        }
    }

    pub(super) fn open_history(&mut self, session: &str, loaded: bool) {
        let Some(checkpoint) = &mut self.checkpoint else {
            return;
        };
        checkpoint.path = self
            .config
            .harness
            .and_then(|agent| key(agent, &self.config.cwd, session))
            .map(|file| checkpoint.dir.join(file));
        checkpoint.last = None;
        if !loaded {
            return;
        }
        let Some(saved) = checkpoint.path.as_deref().and_then(Saved::read) else {
            return;
        };
        // A picker resume creates a thread before it has any journal.
        // A cleared journal, on the other hand, beats an older checkpoint.
        let restore = !self.journal.restored && !self.thread.replaying();
        let withdrawals = saved.withdrawals;
        if !self
            .transcript
            .entries
            .iter()
            .any(|e| matches!(e.kind, EntryKind::User { .. } | EntryKind::Agent { .. }))
        {
            checkpoint.role_before = saved.role_before;
            self.transcript.truncated |= saved.truncated;
            for mut entry in saved.entries {
                let old = entry.id;
                entry.id = self.projector.next_id();
                if restore && withdrawals.contains(old) {
                    self.thread.withdrawals.record(Some(entry.id));
                }
                let change = Change::Push { entry };
                self.emit(change.clone());
                self.find_brief(&change);
            }
            self.thread.seed(&self.transcript.entries);
        } else if restore {
            // Provider replay has its own ids and may only cover a suffix.
            let users = |entry: &&Entry| matches!(entry.kind, EntryKind::User { .. });
            self.thread.withdrawals = withdrawals.remap(
                saved
                    .entries
                    .iter()
                    .rev()
                    .filter(users)
                    .zip(self.transcript.entries.iter().rev().filter(users))
                    .take_while(|(old, new)| same_prompt(old, new))
                    .map(|(old, new)| (old.id, new.id)),
            );
            if withdrawals.pending
                && let Some(summary) = matching_stop(saved.entries.iter(), &self.transcript.entries)
            {
                let change = self.projector.turn(summary);
                self.emit(change);
            }
        }
        if restore {
            self.thread.withdrawals.pending = withdrawals.pending;
        }
        for pull_request in saved.pull_requests {
            self.emit(Change::PullRequest { pull_request });
        }
    }
}

pub(super) fn same_prompt(a: &Entry, b: &Entry) -> bool {
    matches!((&a.kind, &b.kind),
        (EntryKind::User { text, guest, files, .. }, EntryKind::User { text: other, guest: author, files: count, .. })
        if text == other && guest == author && files == count)
}

/// A native replay can supply the messages without the terminal event.
/// Never attach an old summary across another prompt, turn or handoff.
/// The kept entries can be split between matched and unmatched sets.
pub(super) fn matching_stop<'a>(
    saved: impl Iterator<Item = &'a Entry> + Clone,
    replay: &[Entry],
) -> Option<TurnSummary> {
    let boundary = |entry: &&Entry| {
        matches!(
            entry.kind,
            EntryKind::User { .. } | EntryKind::Turn(_) | EntryKind::Handoff(_)
        )
    };
    let latest = replay.iter().rev().find(boundary)?;
    let end = saved
        .clone()
        .filter(|e| !matches!(e.kind, EntryKind::Notice { .. }))
        .max_by_key(|e| e.id)?;
    let EntryKind::Turn(summary) = &end.kind else {
        return None;
    };
    if summary.end != TurnEnd::Cancelled {
        return None;
    }
    let prompt = saved
        .filter(|e| e.id < end.id)
        .filter(boundary)
        .max_by_key(|e| e.id)?;
    same_prompt(prompt, latest).then(|| summary.clone())
}
