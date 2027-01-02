//! Resuming an earlier agent session of a chat's project as a chat, as
//! `/resume` does in an agent's own terminal interface. The sessions come
//! from this computer's traces index (`crate::traces`), queried for the
//! project's folders or the session's id, so an older project's sessions
//! are found however many newer ones other projects have; the project's
//! worktrees are asked of Git, and the index read, off the UI thread.
//!
//! A session opens in a new chat tab beside the chat it was picked from,
//! running `sheprd-acp --resume` in the session's own folder. A session
//! already open in a chat is never given a second writer: picking it shows
//! that chat instead.

mod window;

pub(crate) use window::{Listed, Picker, Running, traces_pool};

use std::path::{Path, PathBuf};

use sheprd_chat_protocol::{Agent, EndpointId, Transcript, restore::own_session};
use sheprd_traces::{ChatClose, MAX_LIMIT, SavedChat, StoreReadPool};

/// The built-in slash command that opens the picker.
pub(crate) const COMMAND: &str = "resume";
/// The most sessions the picker lists.
pub(crate) const ROWS: usize = 50;

/// An earlier session a chat can continue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resumable {
    pub(crate) agent: Agent,
    /// The agent's own session id, which `sheprd-acp --resume` takes.
    pub(crate) session: String,
    pub(crate) cwd: String,
    pub(crate) branch: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) snippet: Option<String>,
    pub(crate) messages: i64,
    /// Unix milliseconds.
    pub(crate) updated_at: Option<i64>,
    pub(crate) closed_at: Option<i64>,
}

/// A closed chat. Its old endpoint may still be attached when
/// Reopen Closed Tab runs ahead of the daemon's close notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClosedChat {
    agent: Agent,
    endpoint: EndpointId,
    saved: Option<std::sync::Arc<ChatClose>>,
}

impl ClosedChat {
    pub(crate) fn remember(&self, cx: &gpui::App) {
        if let Some(saved) = &self.saved {
            crate::traces::service::Service::record_chat_close(cx, saved.as_ref().clone());
        }
    }

    pub(crate) fn endpoint(&self) -> &EndpointId {
        &self.endpoint
    }

    /// A second window may already know the session of the same program.
    pub(crate) fn adds_session_to(&self, earlier: &Self) -> bool {
        self.endpoint == earlier.endpoint && self.saved.is_some() && earlier.saved.is_none()
    }

    pub(crate) fn capture(
        pane: &super::chats::ChatPane,
        reported: &sheprd_client::protocol::ClientShellAgent,
    ) -> Option<(Self, Option<String>)> {
        let endpoint = super::discovery::endpoint(&reported.tokens)?;
        Self::from_endpoint(pane, endpoint)
    }

    pub(crate) fn from_endpoint(
        pane: &super::chats::ChatPane,
        endpoint: EndpointId,
    ) -> Option<(Self, Option<String>)> {
        if pane.target.endpoint != endpoint || pane.target.existing.is_some() {
            return None;
        }
        let transcript = pane.session.transcript();
        let info = transcript.session.as_ref();
        let saved = (pane.target.is_local() && !transcript.entries.is_empty())
            .then(|| ChatClose::capture(transcript))
            .flatten()
            .map(std::sync::Arc::new);
        let agent = saved
            .as_ref()
            .map(|s| s.agent)
            .or_else(|| own_session(transcript).map(|(agent, _)| agent))?;
        let cwd = info
            .and_then(|info| info.cwd.clone())
            .filter(|cwd| !cwd.is_empty());
        Some((
            Self {
                agent,
                endpoint,
                saved,
            },
            cwd,
        ))
    }
}

use sheprd_chat_protocol::thread::continuation::Continuation as SessionStart;

/// The source of a new tab. Editing opens a fresh provider session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    Session(SessionStart),
    Prompt(
        sheprd_chat_protocol::thread::ThreadId,
        sheprd_chat_protocol::EntryId,
    ),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resume {
    source: Source,
    pub(crate) cwd: PathBuf,
}

impl Resume {
    pub(crate) fn provider(session: String, cwd: PathBuf) -> Self {
        Self {
            source: Source::Session(SessionStart::Resume(session)),
            cwd,
        }
    }

    pub(in crate::chat) fn fork(id: sheprd_chat_protocol::thread::ThreadId, cwd: PathBuf) -> Self {
        let session = SessionStart::New(id);
        Self {
            source: Source::Session(session),
            cwd,
        }
    }

    pub(in crate::chat) fn one_use(&self) -> bool {
        matches!(self.source, Source::Session(SessionStart::New(_)))
    }

    pub(in crate::chat) fn prompt(
        thread: sheprd_chat_protocol::thread::ThreadId,
        entry: sheprd_chat_protocol::EntryId,
        cwd: PathBuf,
    ) -> Self {
        Self {
            source: Source::Prompt(thread, entry),
            cwd,
        }
    }

    /// Only plain session IDs or a UUID and a number enter the shell line.
    fn args(&self) -> [String; 2] {
        match &self.source {
            Source::Session(session) => session.args(),
            Source::Prompt(thread, entry) => [
                sheprd_chat_protocol::thread::continuation::EDIT_OPTION.into(),
                format!("{thread}/{}", entry.0),
            ],
        }
    }

    pub(crate) fn insert_into(&self, argv: &mut Vec<String>) {
        let at = argv.len().saturating_sub(1);
        argv.splice(at..at, self.args());
    }

    pub(crate) fn line_words(&self) -> String {
        let [option, id] = self.args();
        format!("{option} {id} ")
    }
}

/// Whether `text`, a composer's whole draft, asks for the picker.
pub(crate) fn asked(text: &str) -> bool {
    text.trim()
        .strip_prefix('/')
        .is_some_and(|name| name == COMMAND)
}

/// Whether the slash list offers `/resume` for `text`: a lone slash, or
/// one followed by the start of its name.
pub(crate) fn offered(text: &str) -> bool {
    text.strip_prefix('/')
        .is_some_and(|typed| COMMAND.starts_with(typed))
}

impl From<SavedChat> for Resumable {
    fn from(row: SavedChat) -> Self {
        Self {
            agent: row.agent,
            session: row.session,
            cwd: row.cwd,
            branch: row.branch,
            title: row.title,
            messages: row.messages,
            updated_at: row.updated_at,
            closed_at: row.closed_at,
            snippet: row
                .snippet
                .map(|text| crate::notifications::safe_text(&text, 240)),
        }
    }
}

/// Whether `cwd` is one of `folders` or inside one.
fn within(cwd: &Path, folders: &[PathBuf]) -> bool {
    folders.iter().any(|folder| cwd.starts_with(folder))
}

/// The rows the picker shows for `query`: those whose title, branch,
/// agent, folder, or id hold it, ignoring case, at most [`ROWS`].
pub(crate) fn matching<'a>(
    rows: &'a [Resumable],
    query: &'a str,
) -> impl Iterator<Item = &'a Resumable> + 'a {
    let query = query.trim().to_lowercase();
    rows.iter()
        .filter(move |row| {
            query.is_empty()
                || [
                    row.title.as_deref(),
                    row.branch.as_deref(),
                    Some(row.agent.display_name()),
                    Some(row.cwd.as_str()),
                    Some(row.session.as_str()),
                ]
                .into_iter()
                .flatten()
                .any(|field| field.to_lowercase().contains(&query))
        })
        .take(ROWS)
}

/// Which sessions [`lookup`] reads from the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Those of the project the folder is in: its repository's worktrees.
    Project(PathBuf),
    /// Every project's, newest first.
    All,
    /// The one its agent calls this.
    Named(String),
}

/// The sessions of `scope` on this computer that a chat can continue,
/// newest first, read from the index `pool` holds; none before it exists.
/// Blocking: run it off the UI thread.
pub(crate) fn lookup(pool: &StoreReadPool, scope: &Scope) -> sheprd_traces::Result<Vec<Resumable>> {
    search(pool, scope, "", MAX_LIMIT)
}

/// Filter the persistent index before limiting the results, including
/// messages in sessions older than the most recent snapshot.
pub(crate) fn search(
    pool: &StoreReadPool,
    scope: &Scope,
    query: &str,
    limit: usize,
) -> sheprd_traces::Result<Vec<Resumable>> {
    read(pool, scope, query, limit, false)
}

/// Read all close records before filtering out running sessions.
pub(crate) fn recently_closed(
    pool: &StoreReadPool,
    scope: &Scope,
    query: &str,
) -> sheprd_traces::Result<Vec<Resumable>> {
    read(pool, scope, query, MAX_LIMIT, true)
}

fn read(
    pool: &StoreReadPool,
    scope: &Scope,
    query: &str,
    limit: usize,
    closed: bool,
) -> sheprd_traces::Result<Vec<Resumable>> {
    let (folders, named) = match scope {
        Scope::Project(dir) => (Some(project_folders(dir)), None),
        Scope::All => (None, None),
        Scope::Named(_) if closed => return Ok(Vec::new()),
        Scope::Named(id) => (None, Some(id.as_str())),
    };
    let rows = pool.with_read_only(|store| {
        store.conversations(folders.as_deref(), query, named, closed, limit)
    })?;
    Ok(rows
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Whether `transcript` is a chat running `session`.
pub(crate) fn runs(transcript: &Transcript, session: &str) -> bool {
    transcript
        .session
        .as_ref()
        .is_some_and(|info| info.id == session)
}

/// The folders of the project `dir` is in: every worktree of its Git
/// repository, else `dir` alone. Blocking: run it off the UI thread.
pub(crate) fn project_folders(dir: &Path) -> Vec<PathBuf> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["worktree", "list", "--porcelain", "-z"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    let mut folders = match output {
        Ok(output) if output.status.success() => {
            worktrees(&String::from_utf8_lossy(&output.stdout))
        }
        Ok(_) => Vec::new(),
        Err(error) => {
            tracing::debug!(%error, "Could not list the project's worktrees");
            Vec::new()
        }
    };
    if !within(dir, &folders) {
        folders.push(dir.to_owned());
    }
    folders
}

/// The worktree folders of `git worktree list --porcelain -z`.
fn worktrees(porcelain: &str) -> Vec<PathBuf> {
    porcelain
        .split('\0')
        .filter_map(|field| field.strip_prefix("worktree "))
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests;
