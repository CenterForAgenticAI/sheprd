//! The chats the person started lately on this host: a new chat's first
//! note lists them, since chats started close together are often one piece
//! of work, and its own first prompt joins them for the next chat.
//!
//! Like memory, this only helps: a file that cannot be opened, read, or
//! written leaves the chat without it.
use sheprd_memory::{
    Checkout,
    recent::{Place, Recent},
};
use std::{path::Path, time::SystemTime};

/// How far back a new chat looks, in seconds.
const WINDOW: i64 = 6 * 60 * 60;
/// The most starts a note lists.
const LISTED: usize = 8;
/// Prompts shorter than this, in characters, are not kept.
const MIN_PROMPT: usize = 10;

#[derive(Debug)]
pub(crate) struct Starts {
    recent: Recent,
    folder: String,
    /// The repository's name, or the folder's outside one.
    name: String,
    checkout: Option<Checkout>,
}

impl Starts {
    /// The host's recent starts, for a chat in `cwd`, in the checkout of
    /// `recall` when there is one; `None` when they cannot be opened.
    pub(crate) fn open(cwd: &Path, recall: Option<&super::Recall>) -> Option<Self> {
        let recent = Recent::open(&sheprd_memory::recent::recent_path()?).ok()?;
        let checkout = recall.map(|recall| recall.checkout().clone());
        Some(Self::with(recent, cwd, checkout))
    }

    pub(crate) fn with(recent: Recent, cwd: &Path, checkout: Option<Checkout>) -> Self {
        let named = checkout
            .as_ref()
            .and_then(|checkout| checkout.common_dir.parent())
            .unwrap_or(cwd);
        Self {
            recent,
            folder: cwd.display().to_string(),
            name: named.file_name().map_or_else(
                || named.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            ),
            checkout,
        }
    }

    /// One line per start within the window, newest first, or `None`.
    pub(crate) fn lines(&self, now: i64) -> Option<String> {
        let found = self.recent.since(now - WINDOW, LISTED).ok()?;
        let lines: Vec<String> = found.iter().map(|start| start.line(now)).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// Keeps `prompt` as this chat's start, unless it is too short to say
    /// anything or a command.
    pub(crate) fn record(&mut self, prompt: &str, now: i64) {
        let prompt = prompt.trim();
        if prompt.chars().count() < MIN_PROMPT || prompt.starts_with('/') {
            return;
        }
        let branch = self.checkout.as_ref().and_then(Checkout::branch);
        let place = Place {
            folder: &self.folder,
            name: &self.name,
            branch: branch.as_deref(),
        };
        let _ = self.recent.record(&place, prompt, now);
    }
}

/// Unix seconds now.
pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}
