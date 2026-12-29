//! Telling the chats here that a phone closed a space, or deleted its
//! worktree: the chat whose agent made that worktree wakes it with the news.

use super::{Hub, Workspace};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, PoisonError},
};

/// Folders one message names; a computer with more is told of the first.
const MAX_OPEN: usize = 256;

/// A space about to close, as the chats hear of it once it did.
pub(crate) struct SpaceLeft {
    folder: PathBuf,
    /// The folders of the other spaces.
    open: Vec<PathBuf>,
    /// Its ID, when no other session here may have the same.
    space: Option<String>,
}

impl Hub {
    /// What closing the space `id` leaves; `None` when no chat here can have
    /// made it a worktree.
    pub(crate) fn space_left(&self, id: &str) -> Option<SpaceLeft> {
        let layout = self.layout();
        // A folder inside WSL is not one of this computer's.
        let here = |space: &Workspace| {
            !matches!(
                self.workspace_target(space.session.as_deref()),
                ConnectTarget::Wsl { .. }
            )
        };
        // The shell of another checkout's space may have moved into it.
        let linked = |space: &Workspace| {
            (space.worktree.as_ref()).is_none_or(|worktree| worktree.is_linked_worktree)
        };
        let left = layout
            .workspace(id)
            .filter(|left| here(left) && linked(left))?;
        let folder = PathBuf::from(&left.cwd);
        let sessions: HashSet<_> = (layout.workspaces.iter())
            .filter_map(|space| space.session.as_deref())
            .collect();
        let alone = left.session.is_none() || sessions.len() == 1;
        let others = layout.workspaces.iter().filter(|space| space.id != id);
        folder.is_absolute().then(|| SpaceLeft {
            folder,
            open: (others.filter(|space| here(space) && linked(space)))
                .filter_map(|space| space.checkout_folder())
                .map(PathBuf::from)
                .filter(|folder| folder.is_absolute())
                .take(MAX_OPEN)
                .collect(),
            space: alone.then(|| super::split_workspace_id(id).1.to_owned()),
        })
    }

    /// Tells every chat, and waits for none: the others, and programs older
    /// than this, take no notice of `folder`. A chat not connected now finds
    /// out by itself, later, when the folder is gone.
    pub(crate) fn tell_space_left(&self, left: &SpaceLeft) {
        let chats = self.chats.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, chat) in chats.values() {
            let chat = Arc::clone(chat);
            let command = Command::SpaceLeft {
                folder: left.folder.clone(),
                open: left.open.clone(),
                space: left.space.clone(),
            };
            tokio::spawn(async move {
                let _ = chat.command(command).await;
            });
        }
    }

    /// An offline hub that connects to the chats of `layout` in `chat_dir`
    /// and whose API calls go to the socket beside `client_socket`.
    #[cfg(all(test, unix))]
    pub(crate) fn offline_with_chats_and_api(
        layout: super::Layout,
        chat_dir: PathBuf,
        client_socket: PathBuf,
    ) -> Arc<Self> {
        let hub = Self::offline_in(layout, Some(chat_dir), Some(client_socket));
        hub.reconcile(&hub.layout());
        Arc::new(hub)
    }
}
