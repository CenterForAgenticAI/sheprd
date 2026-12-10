//! The window's side of [`super::super::chats::Chats::list_origin_pulls`]:
//! where each chat's checkout was made from, as the window knows it.

use crate::{SheprdWindow, repo_items::Kind};

impl SheprdWindow {
    /// Asks a chat in a checkout made for a pull request to list it at
    /// once: its Herdr workspace's folder answers before its session
    /// reports one. Whether any chat was asked.
    pub(super) fn list_chat_origin_pulls(&mut self) -> bool {
        let Some(endpoint) = self.endpoints.get(self.selected_endpoint) else {
            return false;
        };
        let origins = &self.worktree_origins;
        let snapshot = self.live.snapshot.as_deref();
        let workspace_cwd = |pane_id: &str| {
            let snapshot = snapshot?;
            let pane = snapshot.panes.iter().find(|pane| pane.pane_id == pane_id)?;
            snapshot
                .workspaces
                .iter()
                .find(|workspace| workspace.workspace_id == pane.workspace_id)
                .map(|workspace| workspace.new_workspace_cwd.as_str())
        };
        self.chats.list_origin_pulls(|pane_id, cwd| {
            [workspace_cwd(pane_id), cwd]
                .into_iter()
                .flatten()
                .find_map(|cwd| origins.get(&endpoint.id, cwd))
                .filter(|saved| saved.kind == Kind::PullRequest)
                .map(|saved| saved.url.clone())
        })
    }
}
