//! What this chat's agent started and still stands: the chats, each held by
//! a connection of its own ([`super::link`]), and the worktrees, whose
//! folders are looked at. When the person closes or deletes one, from
//! whatever app or phone, the agent is woken with that, as it is with its
//! workers' reports.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    Automatic, CommandId, EntryKind, NoticeLevel, Rejection, StartedChat, StartedWorktree,
    WorkerReport, WorkerState, excerpt::one_line,
};

use super::super::{ConnId, Session, Subscriber, Update};
use crate::briefs;

/// How long a chat may be gone before it counts as closed, and what is
/// closed together gathers: a dropped connection is made again sooner, and
/// deleting a worktree closes its chats first or last.
const GRACE: Duration = Duration::from_secs(6);
/// How often the worktrees' folders are looked at.
const LOOK: Duration = Duration::from_secs(5);
/// How long news waits for room in a full queue.
const RETRY: Duration = Duration::from_secs(30);
/// Chats held at once; one more is refused.
const MAX_CHATS: usize = 64;
/// Worktrees watched; the oldest make room.
const MAX_WORKTREES: usize = briefs::MAX_WORKTREES;
/// Characters of a path or name an update tells.
const MAX_NAME: usize = 240;

const AGAIN: &str = "Do not start it again unless the person asks.";

/// A chat this one's agent started.
struct Child {
    chat: StartedChat,
    /// It reported its task as finished.
    finished: bool,
    /// Its connection, kept out of the clients the chat streams to. Dropping
    /// it closes the connection. `None` once the chat is gone.
    held: Option<Subscriber>,
}

#[derive(Default)]
pub(in crate::session) struct Children {
    chats: Vec<Child>,
    worktrees: Vec<StartedWorktree>,
    /// Worktrees found gone, still to be told.
    gone: Vec<StartedWorktree>,
    /// When to look at the folders again.
    look: Option<Instant>,
    /// When to tell what is gone.
    due: Option<Instant>,
}

impl std::fmt::Debug for Children {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Children")
            .field("chats", &self.chats.len())
            .field("worktrees", &self.worktrees)
            .finish_non_exhaustive()
    }
}

impl Children {
    pub(in crate::session) fn deadline(&self) -> Option<Instant> {
        self.look.into_iter().chain(self.due).min()
    }

    /// The chat held by `conn` is gone, unless it comes back in time.
    pub(in crate::session) fn detached(&mut self, conn: ConnId) {
        let held = |child: &&mut Child| child.held.as_ref().is_some_and(|held| held.conn == conn);
        if let Some(child) = self.chats.iter_mut().find(held) {
            child.held = None;
            self.due = Some(Instant::now() + GRACE);
        }
    }

    /// Notes that a worker's task is done, so its closing is not told as
    /// work cut short.
    pub(super) fn reported(&mut self, report: &WorkerReport) {
        if report.state != WorkerState::Finished || report.pane.is_none() {
            return;
        }
        for child in &mut self.chats {
            if child.chat.pane == report.pane {
                child.finished = true;
            }
        }
    }

    /// Watches the worktrees kept with a continued session, but for those
    /// removed meanwhile: that is old news.
    pub(super) fn restore(&mut self, worktrees: Vec<StartedWorktree>) {
        self.worktrees = worktrees;
        self.worktrees.retain(|tree| !missing(&tree.path));
        self.look = (!self.worktrees.is_empty()).then(|| Instant::now() + LOOK);
    }

    pub(in crate::session) fn worktrees(&self) -> &[StartedWorktree] {
        &self.worktrees
    }

    /// Looks for removed worktrees when it is time to.
    fn look(&mut self, now: Instant) {
        if self.look.is_none_or(|look| now < look) {
            return;
        }
        let (gone, left) = std::mem::take(&mut self.worktrees)
            .into_iter()
            .partition::<Vec<_>, _>(|tree| missing(&tree.path));
        self.worktrees = left;
        self.look = (!self.worktrees.is_empty()).then_some(now + LOOK);
        if !gone.is_empty() {
            self.gone.extend(gone);
            self.due = Some(now + GRACE);
        }
    }

    /// What is gone by `now`, no longer to be told.
    fn take(&mut self, now: Instant) -> Option<(Vec<Child>, Vec<StartedWorktree>)> {
        self.due.filter(|due| now >= *due)?;
        self.due = None;
        let (closed, left) = std::mem::take(&mut self.chats)
            .into_iter()
            .partition(|child| child.held.is_none());
        self.chats = left;
        // One put back in the meantime was only moved out of the way.
        let (gone, back) = std::mem::take(&mut self.gone)
            .into_iter()
            .partition(|tree| missing(&tree.path));
        self.worktrees.extend::<Vec<_>>(back);
        if !self.worktrees.is_empty() {
            self.look.get_or_insert(now + LOOK);
        }
        Some((closed, gone))
    }

    /// Tells it later: the queue had no room.
    fn put_back(&mut self, closed: Vec<Child>, gone: Vec<StartedWorktree>, now: Instant) {
        self.chats.extend(closed);
        self.gone.extend(gone);
        self.due = Some(now + RETRY);
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Holds on to `chat`, which this one's agent started, over the
    /// connection it came on. That connection gets nothing more, not even an
    /// answer, and no longer counts as a client.
    pub(in crate::session) fn hold_started_chat(&mut self, conn: ConnId, chat: StartedChat) {
        let at = self.subscribers.iter().position(|held| held.conn == conn);
        let Some(at) = at else {
            return;
        };
        let held = self.subscribers.remove(at);
        self.emit(sheprd_chat_protocol::Change::Clients {
            count: self.remote_clients(),
        });
        let children = &mut self.briefs.children;
        let known = |child: &&mut Child| child.chat.endpoint == chat.endpoint;
        if let Some(child) = children.chats.iter_mut().find(known) {
            child.chat = chat;
            child.held = Some(held);
        } else if children.chats.len() < MAX_CHATS {
            children.chats.push(Child {
                chat,
                finished: false,
                held: Some(held),
            });
        }
    }

    /// Watches the worktree this chat's agent made.
    pub(in crate::session) fn watch_worktree(
        &mut self,
        worktree: StartedWorktree,
    ) -> Result<(), Rejection> {
        if !worktree.path.is_absolute()
            || worktree.path.as_os_str().len() > briefs::MAX_WORKTREE_PATH
            // A linked worktree's `.git` is a file. One made on another
            // computer is not found here.
            || !worktree.path.join(".git").is_file()
        {
            return Err(Rejection::Other);
        }
        let children = &mut self.briefs.children;
        children
            .worktrees
            .retain(|known| known.path != worktree.path);
        if children.worktrees.len() >= MAX_WORKTREES {
            children.worktrees.remove(0);
        }
        children.worktrees.push(worktree);
        children.look.get_or_insert(Instant::now() + LOOK);
        self.save_worktrees();
        Ok(())
    }

    /// Keeps the worktrees for when the agent's session is continued.
    pub(in crate::session) fn save_worktrees(&mut self) {
        if let Some(dir) = &self.briefs.dir
            && let Some(session) = &self.acp_session
            && let Err(error) =
                briefs::save_worktrees(dir, &session.0, self.briefs.children.worktrees())
        {
            self.notice(
                NoticeLevel::Warning,
                format!("A continued chat may not hear that its worktrees were deleted: {error}"),
            );
        }
    }

    /// Wakes the agent with what was closed or deleted since, once it is due.
    pub(in crate::session) fn poll_children(&mut self, now: Instant) {
        self.briefs.children.look(now);
        let Some((closed, gone)) = self.briefs.children.take(now) else {
            return;
        };
        if !gone.is_empty() {
            self.save_worktrees();
        }
        let ran = self.latest_commands();
        let mut lines = Vec::new();
        for child in &closed {
            if !ran.iter().any(|command| closes(command, &child.chat)) {
                lines.push(chat_words(child));
            }
        }
        for tree in &gone {
            // Its chat's line says so already.
            let told = |child: &Child| child.chat.folder.starts_with(&tree.path);
            if !closed.iter().any(told) && !ran.iter().any(|command| removes(command, &tree.path)) {
                lines.push(worktree_words(tree));
            }
        }
        if lines.is_empty() {
            return;
        }
        let header = Automatic::Workers.header();
        let words = lines.join("\n\n");
        // A chat that ended or was settled has nobody to wake.
        if let Err(Rejection::QueueFull) = self.wake_with(CommandId::random(), header, &words, None)
        {
            self.briefs.children.put_back(closed, gone, now);
        }
    }

    /// The commands the agent ran since the last prompt: what they closed is
    /// no news to it.
    fn latest_commands(&self) -> Vec<&str> {
        self.transcript
            .entries
            .iter()
            .rev()
            .take_while(|entry| !matches!(entry.kind, EntryKind::User { .. }))
            .filter_map(|entry| match &entry.kind {
                EntryKind::Tool(tool) => self.commands.command(&tool.call_id),
                _ => None,
            })
            .collect()
    }
}

/// Whether the folder is certainly gone, rather than out of reach.
fn missing(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

/// Whether `command` removes the worktree at `path`.
fn removes(command: &str, path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| command.contains(name))
        && ["remove", "delete", "rm "]
            .iter()
            .any(|verb| command.contains(verb))
}

/// Whether `command` closes the pane of `chat`, or removes its folder.
fn closes(command: &str, chat: &StartedChat) -> bool {
    let pane = chat.pane.as_deref().filter(|pane| !pane.is_empty());
    pane.is_some_and(|pane| command.contains("close") && command.contains(pane))
        || (missing(&chat.folder) && removes(command, &chat.folder))
}

/// `text` on one line, without the quotes that would end its name.
fn name(text: &str) -> String {
    one_line(&text.replace('"', "'"), MAX_NAME)
}

fn folder(path: &Path) -> String {
    name(&path.to_string_lossy())
}

/// What the agent reads of a closed chat; [`Automatic`] reads it back.
fn chat_words(child: &Child) -> String {
    let StartedChat {
        folder: cwd,
        pane,
        task,
        ..
    } = &child.chat;
    let label = task.as_deref().map_or("Chat without a task".into(), name);
    let pane = pane
        .as_deref()
        .map(|pane| format!(" (pane {})", name(pane)))
        .unwrap_or_default();
    let (deleted, place) = if missing(cwd) {
        (
            " and its folder deleted",
            format!(" The folder was {}.", folder(cwd)),
        )
    } else {
        ("", format!(" Its folder is still there: {}.", folder(cwd)))
    };
    let work = match (task, child.finished) {
        (None, _) => "",
        (Some(_), true) => " It had reported its task finished.",
        (Some(_), false) => " It had not reported its task finished.",
    };
    format!("Worker \"{label}\"{pane} was closed{deleted}.{work}{place} {AGAIN}")
}

/// What the agent reads of a deleted worktree; [`Automatic`] reads it back.
fn worktree_words(tree: &StartedWorktree) -> String {
    let path = folder(&tree.path);
    let label = tree.branch.as_deref().map_or_else(|| path.clone(), name);
    format!(
        "Worktree \"{label}\" was deleted. This chat created it at {path}. \
         Do not create it again unless the person asks."
    )
}
