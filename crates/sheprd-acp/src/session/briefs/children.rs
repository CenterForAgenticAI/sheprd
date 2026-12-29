//! What this chat's agent started and still stands: the chats, each held by
//! a connection of its own ([`super::link`]), and the worktrees. Sheprd's
//! app and phone service say when they close or delete a worktree's space;
//! the folders are looked at now and then for those removed another way. The
//! agent is woken with that, as it is with its workers' reports.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    Automatic, CommandId, NoticeLevel, Rejection, ServerMessage, StartedChat, StartedWorktree,
    WorkerReport, WorkerState, excerpt::one_line,
};

use super::super::{ConnId, Session, Subscriber, Update};
use crate::briefs;

/// How long a chat may be gone before it counts as closed, and what is
/// closed together gathers: a dropped connection is made again sooner, and
/// deleting a worktree closes its chats first or last.
const GRACE: Duration = Duration::from_secs(6);
/// How often the worktrees' folders are looked at, for one deleted without
/// Sheprd or by an app that could not reach this chat.
const LOOK: Duration = Duration::from_secs(60);
/// How long after a space was told closed another word of it is the same
/// news from another app, rather than of a space opened and closed again.
pub(super) const SAME: Duration = Duration::from_secs(60);
/// How long news waits before it is tried again: the queue is full, or the
/// budget is paused.
const RETRY: Duration = Duration::from_secs(30);
/// Chats held at once; one more is refused.
const MAX_CHATS: usize = 64;
/// Worktrees watched; the oldest make room.
const MAX_WORKTREES: usize = briefs::MAX_WORKTREES;
/// Characters of a path or name an update tells.
const MAX_NAME: usize = 240;

const AGAIN: &str = "Do not start it again unless the person asks.";

/// A chat this one's agent started.
pub(super) struct Child {
    pub(super) chat: StartedChat,
    /// It reported its task as finished.
    finished: bool,
    /// Its connection, kept out of the clients the chat streams to. Dropping
    /// it closes the connection. `None` once the chat is gone.
    pub(super) held: Option<Subscriber>,
    /// When the agent closed it itself ([`super::own`]).
    pub(super) own: Option<Instant>,
}

#[derive(Default)]
pub(in crate::session) struct Children {
    pub(super) chats: Vec<Child>,
    pub(super) worktrees: Vec<StartedWorktree>,
    /// Worktrees found gone, still to be told.
    pub(super) gone: Vec<StartedWorktree>,
    /// Folders whose space Sheprd said it closed, still to be told.
    pub(super) left: Vec<PathBuf>,
    /// Those told of while their folder stands, and when: more than one app
    /// may say so ([`SAME`]). Also those the agent closed itself.
    pub(super) told: Vec<(PathBuf, Instant)>,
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

    /// Whether nothing waits to be told. What still stands is no reason to
    /// wait: the worktrees are kept, and the chats connect again.
    pub(super) fn settled(&self) -> bool {
        self.due.is_none()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.chats.is_empty() && self.worktrees.is_empty() && self.gone.is_empty()
    }

    /// The chat held by `conn` is gone, unless it comes back in time.
    pub(in crate::session) fn detached(&mut self, conn: ConnId) {
        let held = |child: &Child| child.held.as_ref().is_some_and(|held| held.conn == conn);
        let now = Instant::now();
        if let Some(at) = self.chats.iter().position(held) {
            if self.chats[at].closed_by_agent(now) {
                self.chats.remove(at);
                return;
            }
            self.chats[at].held = None;
            self.due = Some(now + GRACE);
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
        for tree in &mut self.worktrees {
            // Another space may have its ID since.
            tree.space = None;
        }
        self.look = (!self.worktrees.is_empty()).then(|| Instant::now() + LOOK);
    }

    pub(in crate::session) fn worktrees(&self) -> &[StartedWorktree] {
        &self.worktrees
    }

    /// Sheprd closed `space`, in `folder`, or deleted its worktree. Which
    /// one shows once it is told: an app may say so before the folder goes.
    /// The folder follows the shell of a Herdr 1 space, so its ID goes first.
    /// While another space in the worktree is `open`, only its deletion is
    /// news.
    pub(in crate::session) fn space_left(
        &mut self,
        folder: &Path,
        space: Option<&str>,
        open: &[PathBuf],
    ) {
        // A different space can have its shell in this checkout. Fall
        // back to the closest folder only where an ID is unavailable.
        let tree = self
            .worktrees
            .iter_mut()
            .filter(|tree| match (space, tree.space.as_deref()) {
                (Some(closed), Some(known)) => closed == known,
                _ => folder.starts_with(&tree.path),
            })
            .max_by_key(|tree| {
                (
                    space.is_some() && tree.space.is_some(),
                    tree.path.components().count(),
                )
            });
        let Some(tree) = tree else {
            return;
        };
        if open.iter().any(|open| open.starts_with(&tree.path)) {
            // The original ID no longer identifies the last shared space.
            if space.is_some() {
                tree.space = None;
            }
            let soon = Instant::now() + GRACE;
            self.look = Some(self.look.map_or(soon, |look| look.min(soon)));
        } else if !self.left.contains(&tree.path) {
            self.left.push(tree.path.clone());
            self.due = Some(Instant::now() + GRACE);
        }
    }

    /// Looks for removed worktrees when it is time to.
    fn look(&mut self, now: Instant) {
        if self.look.is_some_and(|look| now >= look) && self.find_gone(now) {
            self.due.get_or_insert(now + GRACE);
        }
    }

    /// Moves the worktrees whose folder is missing to those gone, and says
    /// whether there were any.
    fn find_gone(&mut self, now: Instant) -> bool {
        let (gone, stand) = std::mem::take(&mut self.worktrees)
            .into_iter()
            .partition::<Vec<_>, _>(|tree| missing(&tree.path));
        self.worktrees = stand;
        self.look = (!self.worktrees.is_empty()).then_some(now + LOOK);
        let any = !gone.is_empty();
        self.gone.extend(gone);
        any
    }

    /// What is closed or gone by `now`, no longer to be told.
    fn take(&mut self, now: Instant) -> Option<News> {
        self.due.filter(|due| now >= *due)?;
        self.due = None;
        self.find_gone(now);
        let (closed, left) = std::mem::take(&mut self.chats)
            .into_iter()
            .partition(|child| child.held.is_none());
        self.chats = left;
        // One put back in the meantime was only moved out of the way.
        let (gone, back) = std::mem::take(&mut self.gone)
            .into_iter()
            .partition::<Vec<_>, _>(|tree| missing(&tree.path));
        for tree in back {
            // It may have been made again, and named again.
            if self.worktrees.iter().all(|known| known.path != tree.path) {
                self.worktrees.push(tree);
            }
        }
        if !self.worktrees.is_empty() {
            self.look.get_or_insert(now + LOOK);
        }
        let said = std::mem::take(&mut self.left);
        self.told
            .retain(|(_, at)| now.saturating_duration_since(*at) < SAME);
        let mut left = Vec::new();
        for tree in &mut self.worktrees {
            if said.contains(&tree.path) {
                // A reopened space can have a different ID.
                tree.space = None;
                if !self.told.iter().any(|(path, _)| *path == tree.path) {
                    left.push(tree.clone());
                }
            }
        }
        self.told
            .extend(left.iter().map(|tree| (tree.path.clone(), now)));
        Some(News { closed, gone, left })
    }

    /// Tells it later: the chat took no prompt.
    fn put_back(&mut self, news: News, now: Instant) {
        self.chats.extend(news.closed);
        self.gone.extend(news.gone);
        for tree in news.left {
            self.told.retain(|(path, _)| *path != tree.path);
            self.left.push(tree.path);
        }
        self.due = Some(now + RETRY);
    }
}

/// What the person closed or deleted since the agent last heard.
struct News {
    closed: Vec<Child>,
    /// Worktrees deleted.
    gone: Vec<StartedWorktree>,
    /// Worktrees whose space was closed while the folder stays.
    left: Vec<StartedWorktree>,
}

impl<R: FnMut(Update)> Session<R> {
    /// Holds on to `chat`, which this one's agent started, over the
    /// connection it came on. That connection gets nothing more, an answer
    /// only for a chat that moved, and no longer counts as a client. One too many is refused, so
    /// that it waits longer before it tries again.
    pub(in crate::session) fn hold_started_chat(
        &mut self,
        conn: ConnId,
        id: CommandId,
        chat: StartedChat,
    ) {
        let children = &self.briefs.children.chats;
        if children.len() >= MAX_CHATS
            && !children
                .iter()
                .any(|child| child.chat.endpoint == chat.endpoint)
        {
            return self.ack(conn, id, Some(Rejection::NotReady));
        }
        if chat.moved {
            // It is closed once this is known.
            self.send_to(conn, ServerMessage::Ack { id, rejected: None });
        }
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
            // It connects again when that changes, as when it gets more to do.
            child.finished = chat.finished;
            child.chat = chat;
            child.held = Some(held);
            child.own = None;
        } else {
            children.chats.push(Child {
                finished: chat.finished,
                chat,
                held: Some(held),
                own: None,
            });
        }
    }

    /// Watches the worktree this chat's agent made.
    pub(in crate::session) fn watch_worktree(
        &mut self,
        mut worktree: StartedWorktree,
    ) -> Result<(), Rejection> {
        // Only names to tell it by, and the kept file is bounded.
        let short = |name: &String| name.len() <= briefs::MAX_WORKTREE_PATH;
        worktree.branch = worktree.branch.filter(short);
        worktree.space = worktree.space.filter(short);
        if !worktree.path.is_absolute()
            || worktree.path.as_os_str().len() > briefs::MAX_WORKTREE_PATH
            // A linked worktree's `.git` is a file. One made on another
            // computer is not found here.
            || !worktree.path.join(".git").is_file()
        {
            return Err(Rejection::Other);
        }
        let children = &mut self.briefs.children;
        // Reusing the path supersedes pending news about the old checkout.
        children.forget_worktree(&worktree.path);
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
        // A paused budget is seen here first: trying a prompt would tell the
        // person of the pause again each time.
        if self.briefs.children.due.is_none_or(|due| now < due) {
            return;
        }
        if !self.past_waking() && (self.transcript.read_only || self.budget_paused()) {
            self.briefs.children.due = Some(now + RETRY);
            return;
        }
        self.unshelve();
        self.note_running_closings();
        let Some(news) = self.briefs.children.take(now) else {
            return;
        };
        let News { closed, gone, left } = &news;
        if !gone.is_empty() {
            self.save_worktrees();
        }
        let mut lines: Vec<_> = closed.iter().map(chat_words).collect();
        // A closed chat's line says already what became of its folder.
        let told = |tree: &StartedWorktree| {
            let inside = |child: &Child| child.chat.folder.starts_with(&tree.path);
            closed.iter().any(inside)
        };
        lines.extend(gone.iter().filter(|tree| !told(tree)).map(worktree_words));
        lines.extend(left.iter().filter(|tree| !told(tree)).map(space_words));
        if lines.is_empty() {
            return;
        }
        let header = Automatic::Workers.header();
        let words = lines.join("\n\n");
        let sent = self.wake_with(CommandId::random(), header, &words, None);
        // A chat that ended or was settled has nobody to wake, and news too
        // long for a prompt stays so.
        if sent.is_err_and(|error| error != Rejection::PromptTooLong) && !self.past_waking() {
            self.briefs.children.put_back(news, now);
        }
    }
}

/// Whether the folder is certainly gone, rather than out of reach.
pub(super) fn missing(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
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
        moved,
        pane,
        task,
        ..
    } = &child.chat;
    let label = task.as_deref().map_or("Chat without a task".into(), name);
    let pane = pane
        .as_deref()
        .map(|pane| format!(" (pane {})", name(pane)))
        .unwrap_or_default();
    if *moved {
        return format!(
            "Worker \"{label}\"{pane} was moved to another computer. It goes on there and no \
             longer reports here. {AGAIN}"
        );
    }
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
    let (label, path) = label(tree);
    format!(
        "Worktree \"{label}\" was deleted. This chat created it at {path}. \
         Do not create it again unless the person asks."
    )
}

/// What the agent reads of a worktree whose space alone was closed.
fn space_words(tree: &StartedWorktree) -> String {
    let (label, path) = label(tree);
    format!(
        "Worktree \"{label}\" had its space closed. Its folder is still there: {path}. \
         Do not open it again unless the person asks."
    )
}

/// What a worktree is called, its branch when known, and where it is.
fn label(tree: &StartedWorktree) -> (String, String) {
    let path = folder(&tree.path);
    let label = tree.branch.as_deref().map_or_else(|| path.clone(), name);
    (label, path)
}
