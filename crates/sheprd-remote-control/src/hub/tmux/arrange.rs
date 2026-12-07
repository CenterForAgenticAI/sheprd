//! A phone's split, zoom, rename, or close of a tmux tab Sheprd keeps.
//! tmux keeps no layout here: the tab is Sheprd's, saved with its other
//! tabs. While Sheprd runs, it makes the change (`control::layout`), as for
//! a Herdr 2 tab; while it is closed, the daemon edits the saved tabs file
//! for it (`sheprd_session::saved::edit`), touching only that tab, and
//! starts a split's shell in tmux, labelled for the tab's workspace, so a
//! Sheprd starting meanwhile still lists it there. A tmux terminal no saved
//! tab holds yet has no layout to change: Sheprd gives it a tab when it
//! next runs on this computer.

use super::{pane::terminal_id, scrollback};
use crate::{
    control::layout::Op,
    hub::{
        Error, Hub, Keeper, Result, TabRef,
        core::{self, HeldTabs},
        on_core, sessions,
    },
};
use sheprd_backend::{Backend, Spawn, TerminalId};
use sheprd_session::{
    SESSION_LABEL, SavedTabs, WORKSPACE_LABEL,
    panes::Axis,
    saved::edit::{self, Change},
};
use std::{collections::BTreeMap, path::Path};

/// How the tab ids `core::tmux_tabs` gives read: a tab on the primary
/// session's scope, and one on a named session's.
const SAVED_TAB: &str = "tmux:tab:";
const LOCAL_TAB: &str = "tmux:local-tab:";

/// The kept tab a phone's tmux tab id names; `None` for a terminal no
/// saved tab holds.
pub(super) fn tab_ref(tab: &str) -> Option<TabRef> {
    if let Some(id) = tab.strip_prefix(SAVED_TAB) {
        return Some(TabRef::File(id.parse().ok()?));
    }
    let (session, id) = sessions::split_id(tab.strip_prefix(LOCAL_TAB)?);
    let id = id.parse().ok()?;
    Some(match session {
        Some(name) => TabRef::Named {
            session: name.to_owned(),
            id,
        },
        None => TabRef::File(id),
    })
}

impl Hub {
    /// Who changes the layout of the tmux tab `tab` holding `pane`: Sheprd,
    /// or this daemon for it while it is closed.
    pub(in crate::hub) fn tmux_keeper(&self, tab: &str, pane: &str) -> Result<Option<Keeper>> {
        let terminal = terminal_id(pane).ok_or(Error::UnknownChat)?;
        let tab = tab_ref(tab).ok_or(Error::TmuxUnkept)?;
        Ok(Some(Keeper::Saved {
            tab,
            terminal: terminal.as_str().to_owned(),
        }))
    }

    /// Makes `op` at the tmux terminal `terminal` in Sheprd's kept tab
    /// `tab` while Sheprd is closed. Answers a split's new terminal.
    pub(in crate::hub) async fn arrange_tmux(
        &self,
        tab: TabRef,
        terminal: String,
        op: Op,
    ) -> Result<Option<String>> {
        let (path, primary) = self
            .core
            .as_ref()
            .and_then(|core| core.saved_tabs())
            .ok_or(core::Error::from(core::ArrangeError::NoTabs))?;
        let (path, primary) = (path.to_owned(), primary.map(str::to_owned));
        let (session, id) = match tab {
            TabRef::File(id) => (None, id),
            TabRef::Named { session, id } => (Some(session), id),
            // tmux tabs are never in the core's shared document.
            TabRef::Doc(_) => return Err(Error::TmuxUnkept),
        };
        let scope = match &session {
            Some(name) => self.sessions.local_scopes().remove(name),
            None => primary,
        }
        .ok_or(core::Error::from(core::ArrangeError::Changed))?;
        let at = TerminalId::new(terminal).map_err(core::ArrangeError::from)?;
        on_core(move || {
            let tmux = sheprd_tmux::Tmux::new(scrollback());
            let place = Place {
                path: &path,
                scope: &scope,
                session: session.as_deref(),
                tab: id,
            };
            arrange(&tmux, &place, &at, &op)
        })
        .await
    }
}

/// Where a kept tmux tab is saved.
struct Place<'a> {
    path: &'a Path,
    scope: &'a str,
    session: Option<&'a str>,
    tab: u64,
}

/// Makes `op` at `at` in the saved tab `place` names, starting a split's
/// shell through `backend`. Refused while Sheprd runs, which makes it
/// itself, and when the tab no longer holds `at`.
fn arrange<B>(backend: &B, place: &Place<'_>, at: &TerminalId, op: &Op) -> Result<Option<String>>
where
    B: Backend,
    Error: From<B::Error>,
{
    let held = HeldTabs::hold(place.path).map_err(core::Error::from)?;
    let bytes = held.read().map_err(core::Error::from)?;
    let saved = SavedTabs::parse(&bytes).map_err(|_| changed())?;
    let workspace = saved
        .core_tabs(place.scope)
        .find(|tab| tab.id == place.tab && tab.panes.contains(at))
        .map(|tab| tab.workspace_id.to_owned())
        .ok_or_else(changed)?;
    let (scope, tab) = (place.scope, place.tab);
    let change = match op {
        Op::SplitRight => {
            return split(backend, &held, place, &workspace, at, Axis::Row).map(Some);
        }
        Op::SplitDown => {
            return split(backend, &held, place, &workspace, at, Axis::Column).map(Some);
        }
        Op::Zoom => Change::Zoom(at),
        Op::RenameTab(name) => Change::Rename(name.as_deref()),
        Op::RenamePane(name) => Change::RenamePane {
            at,
            name: name.as_deref(),
        },
        Op::Close => Change::Close,
        Op::RenameWorkspace { .. }
        | Op::CloseWorkspace { .. }
        | Op::RemoveWorktree { .. }
        | Op::HerdrWorkspaceClosing { .. }
        | Op::Show
        | Op::ShowHerdrPane { .. } => return Err(Error::TmuxAction),
    };
    held.edit(|bytes| edit::edit_tab(bytes, scope, tab, change))
        .map_err(core::Error::from)?;
    Ok(None)
}

/// A shell beside `at`, in its folder, then put in the tab; ended again
/// when the tab cannot take it, so none is left unlisted.
fn split<B>(
    backend: &B,
    held: &HeldTabs<'_>,
    place: &Place<'_>,
    workspace: &str,
    at: &TerminalId,
    axis: Axis,
) -> Result<String>
where
    B: Backend,
    Error: From<B::Error>,
{
    let cwd = backend
        .terminals()?
        .into_iter()
        .find(|info| info.id == *at)
        .and_then(|info| info.cwd);
    let mut labels = BTreeMap::new();
    if sheprd_session::tab_workspace(workspace) {
        labels.insert(WORKSPACE_LABEL.to_owned(), workspace.to_owned());
    }
    if let Some(session) = place.session {
        labels.insert(SESSION_LABEL.to_owned(), session.to_owned());
    }
    let new = backend
        .spawn(&Spawn {
            cwd,
            labels,
            ..Spawn::default()
        })?
        .id;
    let placed = held.edit(|bytes| {
        let change = Change::Split {
            at,
            axis,
            new: new.clone(),
        };
        edit::edit_tab(bytes, place.scope, place.tab, change)
    });
    if let Err(error) = placed {
        if let Err(error) = backend.kill(&new) {
            tracing::warn!(%error, "A split's tmux shell stayed after the split failed");
        }
        return Err(core::Error::from(error).into());
    }
    Ok(new.as_str().to_owned())
}

fn changed() -> Error {
    core::Error::from(core::ArrangeError::Changed).into()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
