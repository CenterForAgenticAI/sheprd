//! What the app saved that the daemon reads: its tabs of herdr-core
//! terminals on this computer, which say which agents the app shows and
//! where, and the mutes. Each is read again once its file changes.

use sheprd_backend::TerminalId;
use sheprd_notify::mutes::{Kind, Mutes};
use sheprd_session::saved::{CoreTab, SavedTabs};
use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The device the app names this computer by in its mutes.
const LOCAL: &str = "local";

/// A value read from files, read again when any of them changes size or
/// time.
pub struct Watched<T> {
    paths: Vec<PathBuf>,
    seen: Vec<Option<Stamp>>,
    value: T,
    read: Box<dyn Fn() -> T>,
}

type Stamp = (u64, Option<SystemTime>);

impl<T> Watched<T> {
    pub fn new(paths: Vec<PathBuf>, read: impl Fn() -> T + 'static) -> Self {
        Self {
            seen: paths.iter().map(|path| stamp(path)).collect(),
            paths,
            value: read(),
            read: Box::new(read),
        }
    }

    /// The value, read again when a file changed since.
    pub fn current(&mut self) -> &T {
        let now: Vec<Option<Stamp>> = self.paths.iter().map(|path| stamp(path)).collect();
        if now != self.seen {
            self.seen = now;
            self.value = (self.read)();
        }
        &self.value
    }

    /// The value as [`Self::current`] reads it, to change in memory until
    /// the file changes again.
    pub fn current_mut(&mut self) -> &mut T {
        self.current();
        &mut self.value
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// The saved tabs at `path`; none when missing or damaged.
pub fn read_tabs(path: &Path) -> Option<SavedTabs> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "Cannot read the saved tabs");
            return None;
        }
    };
    SavedTabs::parse(&bytes)
        .map_err(|error| tracing::warn!(%error, "Ignoring damaged saved tabs"))
        .ok()
}

/// The app's view of this computer's agents, for one round.
pub struct View<'a> {
    /// The saved tabs' scope of this computer's daemon.
    pub scope: Option<&'a str>,
    pub tabs: Option<&'a SavedTabs>,
    pub mutes: &'a Mutes,
}

impl View<'_> {
    /// The tab that shows `terminal`, if the app shows it at all.
    pub fn tab(&self, terminal: &TerminalId) -> Option<CoreTab<'_>> {
        let scope = self.scope?;
        self.tabs?
            .core_tabs(scope)
            .find(|tab| tab.panes.contains(terminal))
    }

    /// Whether the app would keep quiet about `terminal`: this computer is
    /// muted, or its tab is, or the tab's workspace.
    pub fn silenced(&self, terminal: &TerminalId) -> bool {
        if self.mutes.host(LOCAL) {
            return true;
        }
        let (Some(scope), Some(tab)) = (self.scope, self.tab(terminal)) else {
            return false;
        };
        self.mutes.kept(scope, Kind::Tab, &tab.id.to_string())
            || self.mutes.kept(scope, Kind::Workspace, tab.workspace_id)
    }

    /// Where `terminal`'s agent works, as the app names it.
    pub fn place(&self, terminal: &TerminalId) -> Option<String> {
        let tab = self.tab(terminal)?;
        let workspace = self.scope.zip(self.tabs).and_then(|(scope, tabs)| {
            tabs.workspaces(scope)
                .find(|workspace| workspace.id == tab.workspace_id)
                .map(|workspace| workspace.label.as_str())
        });
        sheprd_notify::text::place(workspace, Some(tab.title))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
