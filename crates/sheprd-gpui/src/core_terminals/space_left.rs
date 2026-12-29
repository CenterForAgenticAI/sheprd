//! Which of a host's spaces are still open as one closes, for the chats that
//! hear of it ([`crate::chat::Chats::space_left`]).

use crate::{
    SheprdWindow,
    browser::{Scope, Store, scope},
    chat::{Chats, Route},
};
use sheprd_session::Workspace;
use std::path::PathBuf;

/// Folders one message names; a host with more is told of the first.
const MAX_OPEN: usize = 256;

/// Whether `workspace` is no linked worktree's, though its shell may have
/// moved into one.
fn elsewhere(workspace: &Workspace) -> bool {
    (workspace.worktree.as_ref()).is_some_and(|worktree| !worktree.linked)
}

impl SheprdWindow {
    /// Has the chats on the host of `scope` hear that the Herdr 1 space
    /// `workspace` was closed: one whose agent made its worktree tells it.
    pub(crate) fn tell_space_left(&mut self, of: &Scope, workspace: &Workspace, cx: &gpui::App) {
        if elsewhere(workspace) {
            return;
        }
        let host = self.endpoints.iter().find(|host| scope(host) == *of);
        let Some(route) = host.and_then(|host| Chats::daemon_route(&host.connection.target)) else {
            return;
        };
        // Each daemon numbers its own spaces.
        let daemons = (self.endpoints.iter())
            .filter(|host| Chats::daemon_route(&host.connection.target).as_ref() == Some(&route));
        let space = (daemons.count() == 1).then_some(workspace.id.as_str());
        let open = self.open_folders(&route, &workspace.id, cx);
        self.chats.space_left(&route, &workspace.cwd, space, &open);
    }

    /// The folders of the spaces open on the host reached by `route`, but for
    /// `closing`.
    pub(super) fn open_folders(
        &self,
        route: &Route,
        closing: &str,
        cx: &gpui::App,
    ) -> Vec<PathBuf> {
        let store = cx.try_global::<Store>();
        let mut open = Vec::new();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let of = scope(endpoint);
            if self.core_chat_route(&super::Host::of(&of)).as_ref() == Some(route)
                && let Some(store) = store
            {
                let kept = store.kept_workspaces(&of).filter(|kept| kept.id != closing);
                open.extend(kept.map(|kept| PathBuf::from(&kept.cwd)));
            }
            if Chats::daemon_route(&endpoint.connection.target).as_ref() == Some(route)
                && let Some(session) = self.sessions(index).herdr_1
            {
                let others = (session.workspaces.iter())
                    .filter(|other| other.id != closing && !elsewhere(other));
                open.extend(others.map(|other| PathBuf::from(&other.cwd)));
            }
        }
        open.retain(|folder| folder.has_root());
        open.truncate(MAX_OPEN);
        open
    }
}
