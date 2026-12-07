//! Projects Rex's native `session -> window -> split tree -> block` hierarchy
//! into Sheprd's `sheprd_session::panes::Panes` and `sheprd_backend::TerminalInfo`
//! models, and applies incremental `rex.control.v1` events to keep it in sync.

use crate::{
    Error, Result,
    wire::{
        ControlFrame, RexBlock, RexBlockStatus, RexLayoutNode, RexSession, RexSplitDirection,
        RexWindow,
    },
};
use sheprd_backend::{AgentStatus, Change, Exit, Process, RunState, TerminalId, TerminalInfo};
use sheprd_session::panes::{Axis, Node, Panes, Share};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

/// Label key carrying the owning Rex session ID on projected `TerminalInfo`s.
pub const LABEL_SESSION: &str = "rex.session";
/// Label key carrying the owning Rex window (tab) ID.
pub const LABEL_WINDOW: &str = "rex.window";
/// Label key carrying the Rex block ID.
pub const LABEL_BLOCK: &str = "rex.block";
/// Label key carrying the Rex block flavor (e.g. `com.superlogical.terminal.shell`).
pub const LABEL_FLAVOR: &str = "rex.flavor";

const PREFIX: &str = "rex:";
const MAX_LAYOUT_DEPTH: usize = 32;

/// Structured address of one Rex block encoded inside a [`TerminalId`]:
/// `rex:<session_id>:<block_id>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RexAddress {
    pub session_id: String,
    pub block_id: String,
}

impl RexAddress {
    pub fn new(session_id: impl Into<String>, block_id: impl Into<String>) -> Result<Self> {
        let session_id = session_id.into();
        let block_id = block_id.into();
        if !valid_segment(&session_id) || !valid_segment(&block_id) {
            return Err(Error::InvalidAddress);
        }
        Ok(Self {
            session_id,
            block_id,
        })
    }

    pub fn to_terminal_id(&self) -> Result<TerminalId> {
        Ok(TerminalId::new(format!(
            "{PREFIX}{}:{}",
            self.session_id, self.block_id
        ))?)
    }

    pub fn parse(id: &TerminalId) -> Result<Self> {
        let rest = id
            .as_str()
            .strip_prefix(PREFIX)
            .ok_or(Error::InvalidAddress)?;
        // Rex IDs may contain `:` internally (e.g. `session:uuid` / `block:uuid`);
        // split on the boundary before `block:` when present, else the first `:`.
        if let Some(pos) = rest.find(":block:") {
            return Self::new(&rest[..pos], &rest[pos + 1..]);
        }
        let (session_id, block_id) = rest.split_once(':').ok_or(Error::InvalidAddress)?;
        Self::new(session_id, block_id)
    }

    pub fn is_rex(id: &TerminalId) -> bool {
        id.as_str().starts_with(PREFIX)
    }
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(char::is_control)
}

/// One Rex session projected into Sheprd workspace/tab structures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedSession {
    pub session_id: String,
    pub label: String,
    pub cwd: Option<PathBuf>,
    pub tabs: Vec<ProjectedTab>,
}

/// One Rex window projected into a Sheprd tab with its split tree intact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedTab {
    pub window_id: String,
    pub title: Option<String>,
    pub panes: Panes,
    pub blocks: Vec<TerminalInfo>,
}

/// Projects a snapshot of Rex sessions into Sheprd's session/tab/pane tree.
pub fn project_sessions(sessions: &[RexSession]) -> Vec<ProjectedSession> {
    sessions.iter().filter_map(project_session).collect()
}

/// Flattens every block in a Rex session snapshot into [`TerminalInfo`] records.
pub fn flatten_terminals(sessions: &[RexSession]) -> Vec<TerminalInfo> {
    project_sessions(sessions)
        .into_iter()
        .flat_map(|s| s.tabs)
        .flat_map(|t| t.blocks)
        .collect()
}

fn project_session(session: &RexSession) -> Option<ProjectedSession> {
    let mut tabs = Vec::new();
    if !session.windows.is_empty() {
        for window in &session.windows {
            if let Some(tab) = project_window(&session.id, window) {
                tabs.push(tab);
            }
        }
    } else if !session.blocks.is_empty() {
        for block in &session.blocks {
            if let Some(info) = block_to_info(&session.id, None, block) {
                let panes = Panes::single(info.id.clone());
                tabs.push(ProjectedTab {
                    window_id: block.id.clone(),
                    title: block.title.clone().or_else(|| block.label.clone()),
                    panes,
                    blocks: vec![info],
                });
            }
        }
    }
    let cwd = session
        .cwd
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            tabs.iter()
                .flat_map(|t| t.blocks.iter())
                .find_map(|b| b.cwd.clone())
        });
    let label = session
        .label
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| session.id.clone());
    Some(ProjectedSession {
        session_id: session.id.clone(),
        label,
        cwd,
        tabs,
    })
}

fn project_window(session_id: &str, window: &RexWindow) -> Option<ProjectedTab> {
    let mut blocks = Vec::new();
    let panes = if let Some(layout) = &window.layout {
        let mut by_id: HashMap<&str, &RexBlock> = HashMap::new();
        for block in &window.blocks {
            by_id.insert(block.id.as_str(), block);
        }
        let node = convert_node(session_id, &window.id, layout, &by_id, &mut blocks, 0)?;
        match Panes::try_from(node) {
            Ok(panes) => panes,
            Err(_) => {
                // If a Rex window exceeds `MAX_PANES` or has duplicate leaf IDs,
                // keep the first valid block so the window remains reachable.
                let first = blocks.first()?;
                Panes::single(first.id.clone())
            }
        }
    } else {
        for block in &window.blocks {
            if let Some(info) = block_to_info(session_id, Some(&window.id), block) {
                blocks.push(info);
            }
        }
        let first = blocks.first()?;
        let mut panes = Panes::single(first.id.clone());
        let mut anchor = first.id.clone();
        for next in blocks.iter().skip(1) {
            if panes.split(&anchor, Axis::Row, next.id.clone()).is_ok() {
                anchor = next.id.clone();
            }
        }
        panes
    };
    Some(ProjectedTab {
        window_id: window.id.clone(),
        title: window.title.clone(),
        panes,
        blocks,
    })
}

fn convert_node(
    session_id: &str,
    window_id: &str,
    node: &RexLayoutNode,
    metadata: &HashMap<&str, &RexBlock>,
    blocks: &mut Vec<TerminalInfo>,
    depth: usize,
) -> Option<Node> {
    if depth > MAX_LAYOUT_DEPTH {
        return None;
    }
    match node {
        RexLayoutNode::Block(inline) => {
            let block = metadata
                .get(inline.id.as_str())
                .copied()
                .map(|extra| merge_block(inline, extra))
                .unwrap_or_else(|| (**inline).clone());
            let info = block_to_info(session_id, Some(window_id), &block)?;
            let id = info.id.clone();
            blocks.push(info);
            Some(Node::Leaf(id))
        }
        RexLayoutNode::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            let left = convert_node(session_id, window_id, first, metadata, blocks, depth + 1);
            let right = convert_node(session_id, window_id, second, metadata, blocks, depth + 1);
            match (left, right) {
                (Some(first), Some(second)) => Some(Node::Split {
                    axis: match direction {
                        RexSplitDirection::Horizontal => Axis::Row,
                        RexSplitDirection::Vertical => Axis::Column,
                    },
                    share: Share::at(*ratio),
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

fn merge_block(primary: &RexBlock, extra: &RexBlock) -> RexBlock {
    RexBlock {
        id: primary.id.clone(),
        flavor: primary.flavor.clone().or_else(|| extra.flavor.clone()),
        title: primary.title.clone().or_else(|| extra.title.clone()),
        label: primary.label.clone().or_else(|| extra.label.clone()),
        cwd: primary.cwd.clone().or_else(|| extra.cwd.clone()),
        pid: primary.pid.or(extra.pid),
        exit_code: primary.exit_code.or(extra.exit_code),
        exited: primary.exited || extra.exited,
        status: primary.status.clone().or_else(|| extra.status.clone()),
    }
}

fn block_to_info(
    session_id: &str,
    window_id: Option<&str>,
    block: &RexBlock,
) -> Option<TerminalInfo> {
    let address = RexAddress::new(session_id, &block.id).ok()?;
    let id = address.to_terminal_id().ok()?;
    let mut labels = BTreeMap::new();
    labels.insert(LABEL_SESSION.to_owned(), session_id.to_owned());
    labels.insert(LABEL_BLOCK.to_owned(), block.id.clone());
    if let Some(window_id) = window_id {
        labels.insert(LABEL_WINDOW.to_owned(), window_id.to_owned());
    }
    if let Some(flavor) = &block.flavor {
        labels.insert(LABEL_FLAVOR.to_owned(), flavor.clone());
    }
    let agent = block
        .status
        .as_ref()
        .map_or(AgentStatus::Unknown, RexBlockStatus::agent_status);
    let reporter = block
        .status
        .as_ref()
        .and_then(|s| s.app.clone())
        .filter(|s| !s.is_empty());
    let state = if block.exited || block.exit_code.is_some() {
        RunState::Exited(Exit {
            code: block.exit_code,
        })
    } else {
        RunState::Running
    };
    let foreground = block.pid.filter(|pid| *pid > 0).map(|pid| Process {
        argv: Vec::new(),
        name: reporter.clone().unwrap_or_default(),
        pid,
    });
    Some(TerminalInfo {
        agent,
        cwd: block
            .cwd
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from),
        foreground,
        id,
        labels,
        name: block.label.clone(),
        reporter,
        state,
        title: block
            .status
            .as_ref()
            .and_then(|s| s.title.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| block.title.clone()),
    })
}

/// Outcome of applying one `rex.control.v1` event to [`TreeState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeEvent {
    /// Incremental inventory delta.
    Change(Box<Change>),
    /// A structural or previously unseen session/block change arrived; the
    /// watcher must refresh from `session.list` and emit [`Change::Resync`].
    ResyncNeeded,
    /// Event does not affect terminal inventory.
    Ignored,
}

/// Live projected inventory maintained from `session.list` + `rex.control.v1`
/// server-pushed events, producing [`Change`] deltas for `WatchBackend`.
#[derive(Debug, Default)]
pub struct TreeState {
    terminals: BTreeMap<TerminalId, TerminalInfo>,
}

impl TreeState {
    pub fn from_sessions(sessions: &[RexSession]) -> Self {
        let mut terminals = BTreeMap::new();
        for info in flatten_terminals(sessions) {
            terminals.insert(info.id.clone(), info);
        }
        Self { terminals }
    }

    /// Replaces the entire projected inventory from a fresh `session.list`
    /// snapshot and returns the new list.
    pub fn replace(&mut self, sessions: &[RexSession]) -> Vec<TerminalInfo> {
        self.terminals.clear();
        for info in flatten_terminals(sessions) {
            self.terminals.insert(info.id.clone(), info);
        }
        self.snapshot()
    }

    pub fn snapshot(&self) -> Vec<TerminalInfo> {
        self.terminals.values().cloned().collect()
    }

    /// Applies a single `rex.control.v1` event frame. Structural changes
    /// (new sessions, new blocks, layout edits, or updates referencing a block
    /// not yet in the snapshot) return [`TreeEvent::ResyncNeeded`] so new
    /// terminals are never silently dropped.
    pub fn apply_event(&mut self, frame: &ControlFrame) -> TreeEvent {
        let ControlFrame::Event {
            event,
            session_id,
            payload,
        } = frame
        else {
            return TreeEvent::Ignored;
        };
        let session_id = session_id
            .as_deref()
            .or_else(|| payload.get("session_id").and_then(|v| v.as_str()));
        let block_id = payload.get("block_id").and_then(|v| v.as_str());
        let id = session_id
            .zip(block_id)
            .and_then(|(s, b)| RexAddress::new(s, b).ok())
            .and_then(|addr| addr.to_terminal_id().ok());

        match event.as_str() {
            "session.created" | "session_created" | "session.closed" | "session_closed"
            | "window.created" | "window_created" | "window.closed" | "window_closed"
            | "block.created" | "block_created" | "layout.changed" | "layout_changed" => {
                TreeEvent::ResyncNeeded
            }
            "block.closed" | "block_closed" => match id {
                Some(id) => self.terminals.remove(&id).map_or(TreeEvent::Ignored, |_| {
                    TreeEvent::Change(Box::new(Change::Removed(id)))
                }),
                None => TreeEvent::ResyncNeeded,
            },
            "block.pwd_changed" | "pwd_changed" => {
                let Some(id) = id else {
                    return TreeEvent::Ignored;
                };
                let Some(pwd) = payload
                    .get("pwd")
                    .or_else(|| payload.get("cwd"))
                    .and_then(|v| v.as_str())
                else {
                    return TreeEvent::Ignored;
                };
                let Some(info) = self.terminals.get_mut(&id) else {
                    return TreeEvent::ResyncNeeded;
                };
                info.cwd = Some(PathBuf::from(pwd));
                TreeEvent::Change(Box::new(Change::Upsert(info.clone())))
            }
            "block.title_changed" | "title_changed" => {
                let Some(id) = id else {
                    return TreeEvent::Ignored;
                };
                let Some(title) = payload.get("title").and_then(|v| v.as_str()) else {
                    return TreeEvent::Ignored;
                };
                let Some(info) = self.terminals.get_mut(&id) else {
                    return TreeEvent::ResyncNeeded;
                };
                info.title = (!title.is_empty()).then(|| title.to_owned());
                TreeEvent::Change(Box::new(Change::Upsert(info.clone())))
            }
            "block.status_changed" | "program_status" | "session_event" => {
                let Some(id) = id else {
                    return TreeEvent::Ignored;
                };
                let Some(info) = self.terminals.get_mut(&id) else {
                    return TreeEvent::ResyncNeeded;
                };
                if let Some(status_val) = payload.get("status")
                    && let Ok(status) = serde_json::from_value::<RexBlockStatus>(status_val.clone())
                {
                    info.agent = status.agent_status();
                    if let Some(app) = status.app.filter(|s| !s.is_empty()) {
                        info.reporter = Some(app);
                    }
                    if let Some(title) = status.title.filter(|s| !s.is_empty()) {
                        info.title = Some(title);
                    }
                    return TreeEvent::Change(Box::new(Change::Upsert(info.clone())));
                }
                if let Some(code) = payload.get("exit_code").and_then(|v| v.as_i64()) {
                    info.state = RunState::Exited(Exit {
                        code: i32::try_from(code).ok(),
                    });
                    return TreeEvent::Change(Box::new(Change::Upsert(info.clone())));
                }
                TreeEvent::Ignored
            }
            _ => TreeEvent::Ignored,
        }
    }
}
