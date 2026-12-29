//! What this chat's agent closed or removed itself, which is no news to it.
//! Noted as it happens, from the commands it runs and from `sheprd`, which
//! says what a command closed: by the time a closing is told, the agent may
//! have had other prompts since.

use std::{path::Path, time::Instant};

use sheprd_chat_protocol::{AgentClosed, EntryKind, StartedChat, Tool, ToolStatus};

use super::{
    super::{Session, Update},
    children::{Child, Children, SAME, missing},
};

/// Calls still running that are looked at, the newest first.
const MAX_RUNNING: usize = 64;

impl Child {
    /// Whether the agent closed it just now.
    pub(super) fn closed_by_agent(&self, now: Instant) -> bool {
        self.own
            .is_some_and(|at| now.saturating_duration_since(at) < SAME)
    }
}

impl Children {
    /// Notes what `command` closed or removed, and says whether a worktree
    /// went.
    fn ran(&mut self, command: &str, now: Instant) -> bool {
        // One removed by hand is only known by its folder being gone now.
        let gone: Vec<_> = (self.worktrees.iter().chain(&self.gone))
            .filter(|tree| {
                missing(&tree.path)
                    && (names(command, &tree.path, REMOVES)
                        || tree
                            .space
                            .as_deref()
                            .is_some_and(|space| has(command, space, REMOVES)))
            })
            .map(|tree| tree.path.clone())
            .collect();
        for path in &gone {
            self.forget_worktree(path);
        }
        let closed: Vec<_> = (self.worktrees.iter())
            .filter(|tree| {
                names(command, &tree.path, CLOSES)
                    || tree
                        .space
                        .as_deref()
                        .is_some_and(|space| has(command, space, CLOSES))
            })
            .map(|tree| tree.path.clone())
            .collect();
        for path in &closed {
            self.space_closed_by_agent(path, now);
        }
        self.chats_closed_by_agent(now, |chat| {
            closes(command, chat)
                || gone.iter().any(|path| chat.folder.starts_with(path))
                || (missing(&chat.folder) && names(command, &chat.folder, REMOVES))
        });
        !gone.is_empty()
    }

    /// Notes what `sheprd` closed as the agent asked.
    pub(in crate::session) fn closed_by_agent(&mut self, closed: &AgentClosed, now: Instant) {
        for folder in &closed.folders {
            let tree = (self.worktrees.iter()).find(|tree| folder.starts_with(&tree.path));
            if let Some(path) = tree.map(|tree| tree.path.clone()) {
                self.space_closed_by_agent(&path, now);
            }
        }
        self.chats_closed_by_agent(now, |chat| {
            let pane = chat.pane.as_deref().map(address);
            pane.is_some_and(|pane| closed.panes.iter().any(|closed| address(closed) == pane))
        });
    }

    fn forget_worktree(&mut self, path: &Path) {
        self.worktrees.retain(|tree| tree.path != path);
        self.gone.retain(|tree| tree.path != path);
        self.left.retain(|left| left != path);
    }

    fn space_closed_by_agent(&mut self, path: &Path, now: Instant) {
        self.left.retain(|left| left != path);
        self.told.retain(|(told, _)| told != path);
        self.told.push((path.to_owned(), now));
    }

    fn chats_closed_by_agent(&mut self, now: Instant, own: impl Fn(&StartedChat) -> bool) {
        for child in self.chats.iter_mut().filter(|child| own(&child.chat)) {
            child.own = Some(now);
        }
        // One that already went has nothing left to tell.
        self.chats
            .retain(|child| child.held.is_some() || child.own != Some(now));
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Notes what the finished call `tool` closed.
    pub(in crate::session) fn note_closings(&mut self, tool: &Tool) {
        // A conversation replayed as it is continued closes nothing.
        if !self.ready || tool.status != ToolStatus::Completed || self.briefs.children.is_empty() {
            return;
        }
        if let Some(command) = self.commands.command(&tool.call_id)
            && self.briefs.children.ran(command, Instant::now())
        {
            self.save_worktrees();
        }
    }

    /// Notes what the calls that still run closed so far.
    pub(super) fn note_running_closings(&mut self) {
        let running = self.transcript.entries.iter().rev();
        let running = running.filter_map(|entry| match &entry.kind {
            EntryKind::Tool(tool) if tool.status == ToolStatus::InProgress => {
                self.commands.command(&tool.call_id)
            }
            _ => None,
        });
        let mut removed = false;
        for command in running.take(MAX_RUNNING) {
            removed |= self.briefs.children.ran(command, Instant::now());
        }
        if removed {
            self.save_worktrees();
        }
    }
}

const CLOSES: &[&str] = &["close"];
const REMOVES: &[&str] = &["remove", "delete", "rm"];

/// The words of `command`, without quotes and what joins commands.
fn words(command: &str) -> impl Iterator<Item = &str> {
    command
        .split(|c: char| c.is_whitespace() || "\"'`;&|()=".contains(c))
        .filter(|word| !word.is_empty())
}

/// Whether `command` has the word `id` and one of `verbs`.
fn has(command: &str, id: &str, verbs: &[&str]) -> bool {
    words(command).any(|word| word == id) && words(command).any(|word| verbs.contains(&word))
}

/// Whether `command` names the folder at `path`, whole, and one of `verbs`.
fn names(command: &str, path: &Path, verbs: &[&str]) -> bool {
    let folder = |word: &str| {
        let word = Path::new(word);
        word == path || (!word.has_root() && word.file_name() == path.file_name())
    };
    words(command).any(folder) && words(command).any(|word| verbs.contains(&word))
}

/// Whether `command` closes the pane of `chat`, or its whole Herdr space:
/// the pane `w1:p7` is in the space `w1`.
fn closes(command: &str, chat: &StartedChat) -> bool {
    let Some(pane) = chat.pane.as_deref().map(address) else {
        return false;
    };
    let space = pane.split_once(':').map(|(space, _)| space);
    has(command, pane, CLOSES) || space.is_some_and(|space| has(command, space, CLOSES))
}

/// A Herdr 2 terminal is `core:t7` to some commands and `t7` to others.
fn address(pane: &str) -> &str {
    pane.strip_prefix("core:").unwrap_or(pane)
}
