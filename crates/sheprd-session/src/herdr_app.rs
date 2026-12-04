//! The Herdr desktop app's spaces, in its core's `herdr-app` document. That
//! app owns the document: Sheprd reads it, bounded, and never writes it.
//! The phone and the desktop app both list its spaces from here, so they
//! show the same ones.

use crate::panes::{self, Axis, Panes, Share};
use serde::Deserialize;
use serde_json::Value;
use sheprd_backend::TerminalId;
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Write},
};

/// The document's name in the core.
pub const DOC: &str = "herdr-app";
/// The most bytes of the document read.
pub const MAX_BYTES: usize = 1024 * 1024;
/// The most spaces, and the most tabs across them, read.
pub const MAX_TABS: usize = 256;
/// The most levels of one tab's split tree read.
const MAX_DEPTH: usize = 16;

/// The document's spaces, in its order; read only through [`Spaces::read`],
/// so every bound holds.
#[derive(Clone, Debug, Deserialize)]
pub struct Spaces {
    spaces: Vec<Space>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Space {
    folder: String,
    id: String,
    #[serde(default)]
    machine: Option<String>,
    name: String,
    tabs: Vec<Tab>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Tab {
    id: String,
    name: String,
    root: Node,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Node {
    // keep-sorted start
    Block {
        #[serde(default)]
        content: Content,
        #[serde(default)]
        size: Option<Value>,
    },
    Column {
        children: Vec<Node>,
        #[serde(default)]
        size: Option<Value>,
    },
    Row {
        children: Vec<Node>,
        #[serde(default)]
        size: Option<Value>,
    },
    // keep-sorted end
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Content {
    terminal: Option<String>,
}

impl Node {
    /// Its terminals in order, or `None` past the depth or pane bound.
    fn leaves<'a>(&'a self, out: &mut Vec<&'a str>, depth: usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        match self {
            Self::Block { content, .. } => {
                if let Some(terminal) = &content.terminal {
                    if out.len() >= panes::MAX_PANES {
                        return None;
                    }
                    out.push(terminal);
                }
            }
            Self::Column { children, .. } | Self::Row { children, .. } => {
                for child in children {
                    child.leaves(out, depth + 1)?;
                }
            }
        }
        Some(())
    }

    /// Its share of the container holding it: Herdr's weight, or an equal
    /// share for a fixed size or none.
    fn weight(&self) -> f32 {
        let (Self::Block { size, .. } | Self::Column { size, .. } | Self::Row { size, .. }) = self;
        size.as_ref()
            .and_then(|size| size.get("weight"))
            .and_then(Value::as_f64)
            .map(|weight| weight as f32)
            .filter(|weight| weight.is_finite() && *weight > 0.)
            .unwrap_or(1.)
    }

    /// The tree as Sheprd's binary one, keeping the terminals `keep` gives
    /// an id; a container left with one part collapses into it.
    fn panes(&self, keep: &mut impl FnMut(&str) -> Option<TerminalId>) -> Option<panes::Node> {
        let (axis, children) = match self {
            Self::Block { content, .. } => {
                return content
                    .terminal
                    .as_deref()
                    .and_then(keep)
                    .map(panes::Node::Leaf);
            }
            Self::Row { children, .. } => (Axis::Row, children),
            Self::Column { children, .. } => (Axis::Column, children),
        };
        let mut parts: Vec<(panes::Node, f32)> = children
            .iter()
            .filter_map(|child| Some((child.panes(keep)?, child.weight())))
            .collect();
        let (mut node, mut weight) = parts.pop()?;
        while let Some((first, share)) = parts.pop() {
            node = panes::Node::Split {
                axis,
                share: Share::at(share / (share + weight)),
                first: Box::new(first),
                second: Box::new(node),
            };
            weight += share;
        }
        Some(node)
    }
}

/// Counts bytes written, failing past [`MAX_BYTES`].
struct Size(usize);

impl Write for Size {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len();
        if self.0 > MAX_BYTES {
            return Err(io::Error::other("layout exceeds its size limit"));
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Spaces {
    /// The document in `value`, or `None` when it is malformed or past a
    /// bound: too large, too many spaces or tabs, a tab too deep or with
    /// too many panes, or an id empty or used twice.
    pub fn read(value: Value) -> Option<Self> {
        serde_json::to_writer(Size(0), &value).ok()?;
        let doc: Self = serde_json::from_value(value).ok()?;
        if doc.spaces.len() > MAX_TABS
            || doc
                .spaces
                .iter()
                .map(|space| space.tabs.len())
                .sum::<usize>()
                > MAX_TABS
        {
            return None;
        }
        let mut ids = HashSet::new();
        let mut tabs = HashSet::new();
        for space in &doc.spaces {
            if space.id.is_empty() || !ids.insert(&space.id) {
                return None;
            }
            for tab in &space.tabs {
                if tab.id.is_empty() || !tabs.insert(&tab.id) {
                    return None;
                }
                tab.root.leaves(&mut Vec::new(), 0)?;
            }
        }
        Some(doc)
    }

    pub fn spaces(&self) -> &[Space] {
        &self.spaces
    }

    /// Points this computer's spaces at the terminals that replaced those
    /// `replacements` names, as after a core restart recovered them.
    pub fn remap(&mut self, replacements: &BTreeMap<TerminalId, TerminalId>) {
        fn remap(node: &mut Node, replacements: &BTreeMap<TerminalId, TerminalId>, depth: usize) {
            if depth > MAX_DEPTH {
                return;
            }
            match node {
                Node::Block { content, .. } => {
                    if let Some(terminal) = &mut content.terminal
                        && let Some((_, new)) = replacements
                            .iter()
                            .find(|(old, _)| old.as_str() == terminal)
                    {
                        *terminal = new.as_str().to_owned();
                    }
                }
                Node::Column { children, .. } | Node::Row { children, .. } => {
                    for child in children {
                        remap(child, replacements, depth + 1);
                    }
                }
            }
        }
        for space in self.spaces.iter_mut().filter(|space| space.is_local()) {
            for tab in &mut space.tabs {
                remap(&mut tab.root, replacements, 0);
            }
        }
    }
}

impl Space {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The name the user gave it; empty for one named for its folder.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Whether it is this computer's: Herdr qualifies another machine's
    /// space id with that machine (`machine/id`), or names the machine.
    pub fn is_local(&self) -> bool {
        !self.id.contains('/') && self.machine.as_deref().is_none_or(str::is_empty)
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }
}

impl Tab {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The name the user gave it; empty for an unnamed tab.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its terminal addresses, in the order its split tree holds them.
    pub fn terminals(&self) -> Vec<&str> {
        let mut out = Vec::new();
        // Bounded when read, so this never stops short.
        let _ = self.root.leaves(&mut out, 0);
        out
    }

    /// Its split as Sheprd's panes, holding the terminals `keep` gives an
    /// id, each once; `None` when it keeps none.
    pub fn panes(&self, mut keep: impl FnMut(&str) -> Option<TerminalId>) -> Option<Panes> {
        let mut seen = HashSet::new();
        let root = self
            .root
            .panes(&mut |address| keep(address).filter(|terminal| seen.insert(terminal.clone())))?;
        Panes::try_from(root).ok()
    }
}
