//! The window's side of [`super::super::chats::Chats::list_origin_pulls`]:
//! where each chat runs and which host's checkout notes apply to it.

use crate::{
    SheprdWindow,
    chat::{Surface, Target},
    core_terminals::Host,
    repo_items::Kind,
};

impl SheprdWindow {
    /// Asks a chat in a checkout made for a pull request to list it at
    /// once. Only the chat's own folder counts: the one its session reports,
    /// or before it does, its Herdr pane's, which runs the chat's program;
    /// a workspace's folder may be another checkout's. Notes are read on the
    /// host the chat runs on. Whether any chat was asked.
    pub(super) fn list_chat_origin_pulls(&mut self) -> bool {
        let origins = &self.worktree_origins;
        let snapshot = self.live.snapshot.as_deref();
        let endpoints = &self.endpoints;
        let selected = self.selected_endpoint;
        let core = self.core_host();
        let endpoint = |target: &Target| {
            let index = match &target.surface {
                Surface::Herdr => Some(selected),
                Surface::Core(_) => core,
                Surface::RemoteCore { host, .. } => endpoints
                    .iter()
                    .position(|endpoint| Host::of(&crate::browser::scope(endpoint)) == *host),
            }?;
            endpoints.get(index).map(|endpoint| endpoint.id.as_str())
        };
        let pane_cwd = |target: &Target| {
            if target.surface != Surface::Herdr {
                return None;
            }
            let pane = snapshot?
                .panes
                .iter()
                .find(|pane| pane.pane_id == target.pane_id)?;
            pane.foreground_cwd.as_deref().or(pane.cwd.as_deref())
        };
        self.chats.list_origin_pulls(|target, cwd| {
            let endpoint = endpoint(target)?;
            let cwd = cwd.or_else(|| pane_cwd(target))?;
            origins
                .get(endpoint, cwd)
                .filter(|saved| saved.kind == Kind::PullRequest)
                .map(|saved| saved.url.clone())
        })
    }
}
