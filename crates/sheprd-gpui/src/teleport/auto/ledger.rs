//! Which chats still have to hear how their automatic move ended, kept on
//! disk: a chat that asked ended its turn, so a move cut short by a quit or a
//! crash would leave it waiting for ever. Nothing here goes on with a move.
//! [`super::late`] tells the chats the next time the app starts, under the
//! ID that was chosen when the move was asked for, which a chat takes once.

use super::queue::{Queue, Subject};
use crate::{browser::Scope, state_file, teleport::job::Outcome};
use gpui::App;
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{CommandId, EndpointId, EntryId, MoveNews};
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc,
    thread::JoinHandle,
};

/// Moves kept: the few the queue holds, and those of earlier runs whose
/// hosts have not answered since. The oldest go first beyond this.
const MAX_ENTRIES: usize = 32;
/// Bytes in one name, folder or reason.
const MAX_FIELD_BYTES: usize = 4096;
/// Servers named that a chat left behind, and bytes in one name.
const MAX_LEFT: usize = 32;
const MAX_LEFT_BYTES: usize = 128;
/// The fields of an entry, at most: seven that name the worktree and three
/// of its stage.
const MAX_FIELDS: usize = 10;
/// JSON escapes a byte in at most six, plus names, IDs and punctuation.
const MAX_FILE_BYTES: u64 =
    (MAX_ENTRIES * (6 * (MAX_FIELDS * MAX_FIELD_BYTES + MAX_LEFT * MAX_LEFT_BYTES) + 2048)) as u64;
const FILE: &str = "automatic-moves-untold.json";

fn fits(field: &str) -> bool {
    field.len() <= MAX_FIELD_BYTES
}

/// A move whose chat has not heard how it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry {
    /// The news goes out under it, however often it is sent.
    pub(super) id: CommandId,
    /// When the move was asked for, in seconds since the Unix epoch.
    pub(super) at: u64,
    pub(super) scope: Scope,
    pub(super) endpoint: String,
    pub(super) label: String,
    pub(super) workspace: String,
    pub(super) branch: String,
    pub(super) repo_key: String,
    pub(super) repo_label: String,
    pub(super) asker: EndpointId,
    pub(super) stage: Stage,
}

/// How far the move is known to have come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "is")]
pub(super) enum Stage {
    /// It waits, or is being decided.
    Asked,
    /// It runs, and may have left a copy on `host`.
    Started { host: String },
    /// It stays, for `reason` as an agent reads it.
    Stayed { reason: String },
    /// It was committed: the work is on the other host.
    Arrived(Arrived),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Arrived {
    pub(super) endpoint: String,
    pub(super) host: String,
    /// The chat there, and its folder.
    pub(super) chat: EndpointId,
    pub(super) path: String,
    #[serde(default)]
    pub(super) left: Vec<String>,
    /// The source chat's newest entry just before the move: another one
    /// means somebody went on there.
    #[serde(default)]
    pub(super) last: Option<EntryId>,
    /// Whether the source's programs were stopped.
    pub(super) retired: bool,
}

impl Entry {
    pub(super) fn new(id: CommandId, subject: &Subject, at: u64) -> Self {
        Self {
            id,
            at,
            scope: subject.scope.clone(),
            endpoint: subject.place.endpoint_id.clone(),
            label: subject.place.label.clone(),
            workspace: subject.workspace.clone(),
            branch: subject.branch.clone(),
            repo_key: subject.repo_key.clone(),
            repo_label: subject.repo_label.clone(),
            asker: subject.asker.clone(),
            stage: Stage::Asked,
        }
    }

    fn valid(&self) -> bool {
        let names = [
            self.scope.as_str(),
            &self.endpoint,
            &self.label,
            &self.workspace,
            &self.branch,
            &self.repo_key,
            &self.repo_label,
        ];
        names.into_iter().all(fits)
            && match &self.stage {
                Stage::Asked => true,
                Stage::Started { host: field } | Stage::Stayed { reason: field } => fits(field),
                Stage::Arrived(arrived) => {
                    [&arrived.endpoint, &arrived.host, &arrived.path]
                        .into_iter()
                        .all(|field| fits(field))
                        && arrived.left.len() <= MAX_LEFT
                        && arrived.left.iter().all(|name| name.len() <= MAX_LEFT_BYTES)
                }
            }
    }
}

impl Arrived {
    /// Where the chat `asker` landed; `None` when the move did not carry it.
    pub(super) fn of(
        outcome: &Outcome,
        asker: &EndpointId,
        host: &str,
        last: Option<EntryId>,
    ) -> Option<Self> {
        let chat = outcome.chats.iter().find(|chat| chat.from == *asker)?;
        Some(Self {
            endpoint: outcome.endpoint_id.clone(),
            host: host.to_owned(),
            chat: chat.to.clone(),
            path: chat.cwd.clone(),
            left: chat
                .tools
                .iter()
                .filter(|name| name.len() <= MAX_LEFT_BYTES)
                .take(MAX_LEFT)
                .cloned()
                .collect(),
            last,
            retired: outcome.source_retired,
        })
    }

    /// What the chat there hears. `from` is the host it left.
    pub(super) fn news(&self, from: &str) -> MoveNews {
        MoveNews::Moved {
            host: self.host.clone(),
            path: self.path.clone(),
            from: from.to_owned(),
            left: self.left.clone(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    moves: Vec<Entry>,
}

fn parse(bytes: &[u8]) -> crate::Result<Vec<Entry>> {
    let mut saved: Saved = serde_json::from_slice(bytes)?;
    saved.moves.retain(Entry::valid);
    let excess = saved.moves.len().saturating_sub(MAX_ENTRIES);
    saved.moves.drain(..excess);
    Ok(saved.moves)
}

enum Op {
    /// The entry in place of the one with its ID; answers the save when
    /// somebody waits for it.
    Put(Box<Entry>, Option<mpsc::Sender<io::Result<()>>>),
    Remove(CommandId),
    Stop,
}

/// Writes the ledger, from any thread, in the order it is asked to. One
/// without a file keeps nothing.
#[derive(Clone, Default)]
pub(super) struct Pen(Option<mpsc::Sender<Op>>);

impl Pen {
    /// Never waits for the disk.
    pub(super) fn put(&self, entry: Entry) {
        self.send(Op::Put(Box::new(entry), None));
    }

    pub(super) fn remove(&self, id: CommandId) {
        self.send(Op::Remove(id));
    }

    /// Answers once `entry` survives a crash. Not for the UI thread.
    pub(super) fn commit(&self, entry: Entry) -> io::Result<()> {
        let closed = || io::Error::from(io::ErrorKind::NotConnected);
        let (sender, saved) = mpsc::channel();
        self.0
            .as_ref()
            .ok_or_else(closed)?
            .send(Op::Put(Box::new(entry), Some(sender)))
            .map_err(|_| closed())?;
        saved.recv().map_err(|_| closed())?
    }

    fn send(&self, op: Op) {
        if let Some(sender) = &self.0
            && sender.send(op).is_err()
        {
            tracing::debug!("An automatic move is not noted while Sheprd quits");
        }
    }
}

/// What the app keeps of its automatic moves' chats. The default one has no
/// file.
#[derive(Default)]
pub(crate) struct Ledger {
    pub(super) pen: Pen,
    worker: Option<JoinHandle<()>>,
    /// What an earlier run left.
    pub(super) left: Vec<super::late::Left>,
}

impl Ledger {
    /// Called before starting GPUI. A secondary app tells nobody: the
    /// primary's moves may still be under way.
    pub(crate) fn load() -> Self {
        if crate::instance::is_secondary() {
            return Self::default();
        }
        Self::at(crate::preferences::state_dir().map(|dir| dir.join(FILE)))
    }

    pub(super) fn at(path: Option<PathBuf>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        // An unreadable file names no chat, so there is nothing to keep it
        // for; the moves from now on still need one.
        let entries = state_file::read(&path, MAX_FILE_BYTES)
            .and_then(|bytes| bytes.as_deref().map_or(Ok(Vec::new()), parse))
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Cannot read which chats wait for news of a move");
                Vec::new()
            });
        let left = entries.iter().cloned().map(Into::into).collect();
        let (sender, asked) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("automatic-moves-untold".into())
            .spawn(move || serve(&asked, &path, entries));
        match started {
            Ok(worker) => Self {
                pen: Pen(Some(sender)),
                worker: Some(worker),
                left,
            },
            Err(error) => {
                tracing::warn!(%error, "Automatic moves stay off: cannot note their chats");
                Self {
                    left,
                    ..Self::default()
                }
            }
        }
    }

    /// Hands it to the queue.
    pub(crate) fn install(self, cx: &mut App) {
        cx.default_global::<Queue>().ledger = self;
        cx.on_app_quit(|cx| {
            let mut ledger = std::mem::take(&mut cx.global_mut::<Queue>().ledger);
            cx.background_executor()
                .spawn(async move { ledger.finish() })
        })
        .detach();
    }

    /// Writes what was asked for, then takes no more: a move that has not
    /// been committed by then never is. Blocks.
    pub(super) fn finish(&mut self) {
        // Moves under way hold pens too, so dropping this one ends nothing.
        self.pen.send(Op::Stop);
        self.pen = Pen::default();
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::warn!("The writer of automatic moves panicked");
        }
    }
}

fn serve(asked: &mpsc::Receiver<Op>, path: &Path, mut entries: Vec<Entry>) {
    for op in asked {
        match op {
            Op::Put(entry, waiting) => {
                let before = waiting.is_some().then(|| entries.clone());
                let mut saved = put(&mut entries, *entry).and_then(|()| save(path, &entries));
                if saved.is_ok() && waiting.is_some() {
                    saved = std::fs::File::open(path).and_then(|file| file.sync_all());
                }
                if let Err(error) = &saved {
                    tracing::warn!(%error, "Could not note an automatic move");
                    // Whoever waits goes on as if it had not been asked for.
                    if let Some(before) = before {
                        entries = before;
                        drop(save(path, &entries));
                    }
                }
                if let Some(waiting) = waiting {
                    drop(waiting.send(saved));
                }
            }
            Op::Remove(id) => {
                let count = entries.len();
                entries.retain(|entry| entry.id != id);
                if entries.len() != count
                    && let Err(error) = save(path, &entries)
                {
                    tracing::warn!(%error, "Could not forget an automatic move");
                }
            }
            Op::Stop => return,
        }
    }
}

fn put(entries: &mut Vec<Entry>, entry: Entry) -> io::Result<()> {
    if !entry.valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    match entries.iter_mut().find(|kept| kept.id == entry.id) {
        Some(kept) => *kept = entry,
        None => entries.push(entry),
    }
    let excess = entries.len().saturating_sub(MAX_ENTRIES);
    entries.drain(..excess);
    Ok(())
}

fn save(path: &Path, entries: &[Entry]) -> io::Result<()> {
    state_file::write(path, &serde_json::json!({ "moves": entries })).map_err(io::Error::other)
}
