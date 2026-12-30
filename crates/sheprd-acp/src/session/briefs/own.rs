//! What this chat's agent closed or removed itself, which is no news to it.
//! Noted as it happens, from the commands it runs and from `sheprd`, which
//! says what a command closed: by the time a closing is told, the agent may
//! have had other prompts since.

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use sheprd_chat_protocol::{AgentClosed, EntryKind, StartedChat, Tool, ToolStatus};

use super::{
    super::{Session, Update},
    children::{Child, Children, SAME, missing},
};

/// Shells within shells whose scripts are read for what they close.
const NESTED: usize = 2;
/// Git's options before its command whose value may be the next word.
const GIT_VALUES: &[&str] = &[
    "--attr-source",
    "--config-env",
    "--git-dir",
    "--namespace",
    "--super-prefix",
    "--work-tree",
    "-C",
    "-c",
];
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
        let targets = Targets::of(command);
        let gone: Vec<_> = (self.worktrees.iter().chain(&self.gone))
            .filter(|tree| {
                (targets.removes(&tree.path)
                    || tree
                        .space
                        .as_ref()
                        .is_some_and(|id| targets.removed_spaces.contains(id)))
                    && missing(&tree.path)
            })
            .map(|tree| tree.path.clone())
            .collect();
        for path in &gone {
            self.forget_worktree(path);
        }
        let closed: Vec<_> = (self.worktrees.iter())
            .filter(|tree| {
                tree.space
                    .as_ref()
                    .is_some_and(|id| targets.spaces.contains(id))
            })
            .map(|tree| tree.path.clone())
            .collect();
        for path in &closed {
            self.space_closed_by_agent(path, now);
        }
        self.chats_closed_by_agent(now, |chat| {
            targets.closes(chat)
                || gone.iter().any(|path| chat.folder.starts_with(path))
                || (targets.removes(&chat.folder) && missing(&chat.folder))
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

    pub(super) fn forget_worktree(&mut self, path: &Path) {
        self.worktrees.retain(|tree| tree.path != path);
        self.gone.retain(|tree| tree.path != path);
        self.left.retain(|left| left != path);
        self.told.retain(|(told, _)| told != path);
    }

    fn space_closed_by_agent(&mut self, path: &Path, now: Instant) {
        self.left.retain(|left| left != path);
        // A space opened there later has another ID, and no app may be
        // connected to say that this one closed.
        if let Some(tree) = self.worktrees.iter_mut().find(|tree| tree.path == path) {
            tree.space = None;
        }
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

/// Only the operands of a close or removal can explain a disappearance.
/// In particular, a tab ID is not a pane ID. Sheprd reports those panes
/// separately in AgentClosed, including for close-finished.
#[derive(Default)]
struct Targets {
    spaces: Vec<String>,
    panes: Vec<String>,
    removed_spaces: Vec<String>,
    paths: Vec<String>,
}

impl Targets {
    fn of(command: &str) -> Self {
        let mut targets = Self::default();
        let programs = ["sheprd", "herdr", "git", "rm", "rmdir"];
        crate::pull_requests::visit_commands(
            command,
            &programs,
            NESTED,
            &mut |program, mut args| {
                if args.contains(&"--dry-run") {
                    return;
                }
                if program == "git" {
                    while let [option, rest @ ..] = args
                        && option.starts_with('-')
                    {
                        // The others have their value in the same word, or none.
                        let apart = usize::from(GIT_VALUES.contains(option));
                        args = rest.get(apart..).unwrap_or_default();
                    }
                }
                let (out, operands) = match (program, args) {
                    ("sheprd", ["space", "close", rest @ ..])
                    | ("herdr", ["workspace", "close", rest @ ..]) => (&mut targets.spaces, rest),
                    ("herdr", ["pane", "close", rest @ ..]) => (&mut targets.panes, rest),
                    ("herdr", ["worktree", "remove", rest @ ..]) => {
                        for (i, arg) in rest.iter().enumerate() {
                            if let Some(id) = arg.strip_prefix("--workspace=") {
                                targets.removed_spaces.push(id.to_owned());
                            } else if *arg == "--workspace"
                                && let Some(id) = rest.get(i + 1)
                            {
                                targets.removed_spaces.push((*id).to_owned());
                            }
                        }
                        return;
                    }
                    ("git", ["worktree", "remove", rest @ ..]) => (&mut targets.paths, rest),
                    ("rm" | "rmdir", rest) => (&mut targets.paths, rest),
                    _ => return,
                };
                out.extend(
                    operands
                        .iter()
                        .take_while(|arg| !arg.starts_with('#'))
                        .filter(|arg| !arg.starts_with('-'))
                        .map(|arg| (*arg).to_owned()),
                );
            },
        );
        targets
    }

    fn removes(&self, path: &Path) -> bool {
        self.paths.iter().any(|arg| {
            let named = Path::new(arg);
            if named.has_root() {
                return named == path;
            }
            // Relative to a folder not known here, or to the home folder or
            // a variable: what follows says enough of a folder that is gone.
            let mut parts = named.components().peekable();
            while parts
                .next_if(|part| {
                    let part = part.as_os_str().to_string_lossy();
                    part == "." || part == ".." || part.starts_with(['~', '$'])
                })
                .is_some()
            {}
            parts.peek().is_some() && path.ends_with(parts.collect::<PathBuf>())
        })
    }

    fn closes(&self, chat: &StartedChat) -> bool {
        let Some(pane) = chat.pane.as_deref().map(address) else {
            return false;
        };
        self.panes.iter().any(|id| address(id) == pane)
            || pane
                .split_once(':')
                .is_some_and(|(space, _)| self.spaces.iter().any(|id| id == space))
    }
}

/// A Herdr 2 terminal is `core:t7` to some commands and `t7` to others.
fn address(pane: &str) -> &str {
    pane.strip_prefix("core:").unwrap_or(pane)
}
