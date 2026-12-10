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
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result};
use crossbeam_channel::{Sender, bounded};
use sheprd_chat_protocol::{Author as Who, Image};
use sheprd_library::{Author, Host, Library, New, capture::Chat};
use sheprd_traces::redact::Redactor;
use uuid::Uuid;

/// What waits to be recorded; past it, items are dropped rather than the
/// chat held up.
const WAITING: usize = 256;
/// How long an `export` spends importing old threads before it answers: well
/// within what a reader waits. The next one goes on from there.
const IMPORT: Duration = Duration::from_secs(10);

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
pub(crate) struct Recorder(Sender<Record>);

impl Recorder {
    /// Starts recording to this host's library; `None` without one.
    pub(crate) fn start() -> Option<Self> {
        let path = sheprd_library::path()?;
        Self::start_at(
            path,
            sheprd_chat_protocol::thread::threads_dir(),
            local_host,
        )
    }

    /// Records to the library at `path`, after taking in the threads kept
    /// in `threads`.
    pub(crate) fn start_at(
        path: PathBuf,
        threads: Option<PathBuf>,
        host: impl FnOnce() -> Option<Host> + Send + 'static,
    ) -> Option<Self> {
        let (sender, receiver) = bounded::<Record>(WAITING);
        thread::Builder::new()
            .name("acp-library".to_owned())
            .spawn(move || {
                let Some(host) = host() else { return };
                let Ok(mut library) = Library::open(&path) else {
                    return;
                };
                let _ = import(&mut library, &host, threads.as_deref(), None);
                let secrets = Redactor::new(None);
                let mut repository: Option<(PathBuf, Option<String>)> = None;
                for mut record in receiver {
                    if repository
                        .as_ref()
                        .is_none_or(|(cwd, _)| *cwd != record.chat.cwd)
                    {
                        repository =
                            Some((record.chat.cwd.clone(), repository_of(&record.chat.cwd)));
                    }
                    record.chat.repository = repository.as_ref().and_then(|(_, name)| name.clone());
                    for new in items(record, &secrets) {
                        let _ = library.record(&host, new);
                    }
                }
            })
            .ok()?;
        Some(Self(sender))
    }

    pub(crate) fn record(&self, record: Record) {
        let _ = self.0.try_send(record);
    }
}

fn items(record: Record, secrets: &Redactor) -> Vec<New> {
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
        Sent::Message(text) => chat.message(&text, entry, at, |url| public(secrets, url)),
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

/// Whether `url` holds nothing the redactor takes for a secret, as a signed
/// address does.
fn public(secrets: &Redactor, url: &str) -> bool {
    secrets.redact(url) == url
}

/// This computer, as Traces names it.
fn local_host() -> Option<Host> {
    let traces = sheprd_traces::path()?;
    let host = sheprd_traces::Host::local(traces.parent()?).ok()?;
    Some(Host {
        id: host.id,
        label: host.label,
    })
}

/// The name of the repository `cwd` is in, whichever worktree that is.
fn repository_of(cwd: &Path) -> Option<String> {
    let common = sheprd_memory::Checkout::find(cwd).ok()?.common_dir;
    let named = if common.file_name()? == ".git" {
        common.parent()?
    } else {
        &common
    };
    let name = named.file_name()?.to_str()?;
    Some(name.strip_suffix(".git").unwrap_or(name).to_owned())
}

/// Takes in the threads kept in `dir` before the library was.
fn import(
    library: &mut Library,
    host: &Host,
    dir: Option<&Path>,
    limit: Option<Duration>,
) -> sheprd_library::Result<usize> {
    let Some(dir) = dir else { return Ok(0) };
    let secrets = Redactor::new(None);
    sheprd_library::import::threads(library, host, dir, limit, repository_of, |url| {
        public(&secrets, url)
    })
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
            let host = local_host();
            if let Some(host) = &host {
                let threads = sheprd_chat_protocol::thread::threads_dir();
                import(&mut library, host, threads.as_deref(), Some(IMPORT))?;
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
