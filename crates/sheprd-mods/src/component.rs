//! A component an agent draws in a chat message: one `main.luau`, run under
//! tighter budgets than a mod a person installed, since nobody reviewed it.
//! The app draws it; the agent's `show` tool first tries it out here, so
//! what is wrong with it reaches the agent rather than the person.

use crate::{Data, Limits, Mod, Node, Result, Sources, State};
use std::{num::NonZeroUsize, time::SystemTime};

/// Bytes of a component's source.
pub const MAX_COMPONENT_SOURCE: usize = 32 * 1024;
/// Bytes one component's state may hold.
const MEMORY: NonZeroUsize = match NonZeroUsize::new(2 * 1024 * 1024) {
    Some(bytes) => bytes,
    None => NonZeroUsize::MIN,
};
/// Controls tried by [`Component::check`]; each loads the component anew.
const MAX_TRIED: usize = 24;
/// The manifest every component runs under: no places, no app state.
const MANIFEST: &str = "name = \"chat\"\napi = 1\n";

/// A loaded component and what it drew first.
#[derive(Debug)]
pub struct Component {
    pub module: Mod,
    /// `None` when its `view` returned nil.
    pub tree: Option<Node>,
}

impl Component {
    /// Budgets for one component, keeping the memory and the work per call
    /// small while many chats stay open.
    pub fn limits() -> Limits {
        let mut limits = Limits::default();
        limits.luau.interrupts = 100_000;
        limits.luau.memory = MEMORY;
        limits.nodes = 400;
        limits
    }

    /// Loads `source` and draws it once.
    pub fn load(source: &str, now: SystemTime) -> Result<Self> {
        let files = [
            ("mod.toml".to_owned(), MANIFEST.as_bytes().to_vec()),
            ("main.luau".to_owned(), source.as_bytes().to_vec()),
        ];
        let sources = Sources::new(files)?;
        let mut module = Mod::load(&sources, Self::limits(), now)?;
        let tree = module.view(&State::default(), now)?;
        Ok(Self { module, tree })
    }

    /// Loads and draws `source`, then uses each of its first controls once,
    /// each on a fresh copy, so an `update` or a later `view` that fails is
    /// found before a person clicks it.
    pub fn check(source: &str, now: SystemTime) -> std::result::Result<Self, Fault> {
        let load = || Self::load(source, now).map_err(|error| Fault { msg: None, error });
        let component = load()?;
        let messages = component
            .tree
            .as_ref()
            .map(Node::messages)
            .unwrap_or_default();
        for msg in messages.into_iter().take(MAX_TRIED) {
            let mut tried = load()?;
            let used = tried
                .module
                .update(&msg, now)
                .and_then(|_| tried.module.view(&State::default(), now));
            if let Err(error) = used {
                return Err(Fault {
                    msg: Some(msg),
                    error,
                });
            }
        }
        Ok(component)
    }
}

/// Why a component was refused, and the message that brought it out when
/// it drew but failed once used.
#[derive(Debug, thiserror::Error)]
#[error("{}{error}", .msg.as_ref().map(|msg| format!("after the message {msg}: ")).unwrap_or_default())]
pub struct Fault {
    pub msg: Option<Data>,
    #[source]
    pub error: crate::Error,
}
