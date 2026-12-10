//! The host's library (`sheprd_library`): what this chat sends goes in as it
//! is sent, and `sheprd-acp library` hands items, copies, and purges to the
//! other computers that read it.
//!
//! Recording runs on its own thread, as it decodes pictures, copies files,
//! and waits for other chats' writes; the conversation never waits for it.
//! The library only helps: a chat whose library cannot be opened goes
//! without, and `sheprd-acp` keeps no log, so the app's Library page is
//! where a broken one is reported.

use std::{
    io::{self, Write as _},
    path::PathBuf,
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded};
use sheprd_chat_protocol::{Author as Who, Image};
use sheprd_library::{
    Author, Host, Library, New,
    capture::Chat,
    local::{self, Secrets},
};
use uuid::Uuid;

/// What waits to be recorded; past it, items are dropped rather than the
/// chat held up.
const WAITING: usize = 256;
/// How long an `export` spends importing old threads before it answers: well
/// within what a reader waits. The next one goes on from there.
const IMPORT: Duration = Duration::from_secs(10);
/// How long a chat imports old threads before it looks for something new to
/// record.
const SLICE: Duration = Duration::from_secs(1);
/// How long a chat that ends waits for what it sent to be written.
pub(crate) const FINISH: Duration = Duration::from_secs(5);

/// Something sent, as the session saw it.
pub(crate) enum Sent {
    File {
        path: PathBuf,
        prompt: Option<String>,
    },
    Message(String),
    Picture {
        author: Who,
        image: Image,
        caption: Option<String>,
        prompt: Option<String>,
    },
}

/// Something sent, with where and when.
pub(crate) struct Record {
    pub(crate) at: i64,
    pub(crate) chat: Chat,
    pub(crate) entry: u64,
    pub(crate) sent: Sent,
}

/// The thread that writes to the library.
#[derive(Clone, Debug)]
pub(crate) struct Recorder {
    /// Closes when the thread has written everything and ended.
    done: Receiver<()>,
    sender: Sender<Record>,
}

impl Recorder {
    /// Starts recording to this host's library; `None` without one.
    pub(crate) fn start() -> Option<Self> {
        let path = sheprd_library::path()?;
        Self::start_at(
            path,
            sheprd_chat_protocol::thread::threads_dir(),
            local::host,
        )
    }

    /// Records to the library at `path`, and between records takes in the
    /// threads kept in `threads`.
    pub(crate) fn start_at(
        path: PathBuf,
        threads: Option<PathBuf>,
        host: impl FnOnce() -> Option<Host> + Send + 'static,
    ) -> Option<Self> {
        let (sender, receiver) = bounded::<Record>(WAITING);
        let (ended, done) = bounded::<()>(0);
        thread::Builder::new()
            .name("acp-library".to_owned())
            .spawn(move || {
                let _ended = ended;
                let Some(host) = host() else { return };
                let Ok(library) = Library::open(&path) else {
                    return;
                };
                Writer {
                    host,
                    library,
                    repository: None,
                    secrets: Secrets::default(),
                }
                .run(&receiver, threads);
            })
            .ok()?;
        Some(Self { done, sender })
    }

    pub(crate) fn record(&self, record: Record) {
        let _ = self.sender.try_send(record);
    }

    /// Waits until what was recorded is written, at most `limit`: a headless
    /// chat's program ends as soon as its agent does.
    pub(crate) fn finish(self, limit: Duration) {
        let Self { done, sender } = self;
        drop(sender);
        // Nothing is ever sent: it closes, or the time passes.
        let _ = done.recv_timeout(limit);
    }
}

struct Writer {
    host: Host,
    library: Library,
    /// The folder last recorded from, with its repository's name.
    repository: Option<(PathBuf, Option<String>)>,
    secrets: Secrets,
}

impl Writer {
    fn run(mut self, receiver: &Receiver<Record>, threads: Option<PathBuf>) {
        let mut importing = threads.filter(|_| self.library.importing().unwrap_or(false));
        loop {
            let record = match &importing {
                // What is sent now goes ahead of old chats.
                Some(dir) => match receiver.try_recv() {
                    Ok(record) => record,
                    Err(TryRecvError::Disconnected) => return,
                    Err(TryRecvError::Empty) => {
                        let read =
                            local::import(&mut self.library, &self.host, Some(dir), Some(SLICE));
                        if read.is_err() || !self.library.importing().unwrap_or(false) {
                            importing = None;
                        }
                        continue;
                    }
                },
                None => match receiver.recv() {
                    Ok(record) => record,
                    Err(_) => return,
                },
            };
            self.write(record);
        }
    }

    fn write(&mut self, mut record: Record) {
        let cwd = &record.chat.cwd;
        if self
            .repository
            .as_ref()
            .is_none_or(|(known, _)| known != cwd)
        {
            self.repository = Some((cwd.clone(), local::repository(cwd)));
        }
        record.chat.repository = self.repository.as_ref().and_then(|(_, name)| name.clone());
        for new in items(record, &self.secrets) {
            let _ = self.library.record(&self.host, new);
        }
    }
}

fn items(record: Record, secrets: &Secrets) -> Vec<New> {
    let Record {
        at,
        chat,
        entry,
        sent,
    } = record;
    match sent {
        Sent::File { path, prompt } => {
            let label = prompt.as_deref().and_then(sheprd_library::capture::words);
            chat.file(Author::User, &path, label.as_deref(), entry, at)
                .into_iter()
                .collect()
        }
        Sent::Message(text) => chat.message(&text, entry, at, |url| secrets.allow(url)),
        Sent::Picture {
            author,
            image,
            caption,
            prompt,
        } => chat
            .picture(
                author,
                &image,
                caption.as_deref(),
                prompt.as_deref(),
                entry,
                at,
            )
            .into_iter()
            .collect(),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// One page of what changed after a sequence.
    Export { after: i64, replica: Option<Uuid> },
    /// One item's content, on standard output.
    Fetch(Uuid),
    /// Remove the copies of what was sent before a time, or say what that
    /// would remove.
    Purge { before: i64, dry_run: bool },
}

pub(crate) fn run(command: Command) -> Result<()> {
    let path = sheprd_library::path().context("no state directory for the library")?;
    let mut library = Library::open(&path)?;
    let mut out = io::stdout().lock();
    match command {
        Command::Export { after, replica } => {
            let host = local::host();
            if let Some(host) = &host {
                let threads = sheprd_chat_protocol::thread::threads_dir();
                local::import(&mut library, host, threads.as_deref(), Some(IMPORT))?;
            }
            let mut page = library.export(replica, after)?;
            page.host = host;
            out.write_all(&sheprd_library::sync::encode(&page)?)?;
        }
        Command::Fetch(id) => {
            let (_, path) = library.file(id)?;
            io::copy(&mut std::fs::File::open(path)?, &mut out)?;
        }
        Command::Purge { before, dry_run } => {
            let purged = if dry_run {
                library.purgeable(before)?
            } else {
                library.purge(before)?
            };
            serde_json::to_writer(&mut out, &purged)?;
        }
    }
    out.flush()?;
    Ok(())
}
