//! Telling the chats here that a phone closed a space, or deleted its
//! worktree: the chat whose agent made that worktree wakes it with the news.

use super::Hub;
use sheprd_chat_protocol::Command;
use std::{
    path::Path,
    sync::{Arc, PoisonError},
};

impl Hub {
    /// Tells every chat, and waits for none: the others, and programs older
    /// than this, take no notice of `folder`. A chat not connected now finds
    /// out by itself, later, when the folder is gone.
    pub(crate) fn tell_space_left(&self, folder: &str) {
        let folder = Path::new(folder);
        if !folder.is_absolute() {
            return;
        }
        let chats = self.chats.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, chat) in chats.values() {
            let chat = Arc::clone(chat);
            let command = Command::SpaceLeft {
                folder: folder.to_owned(),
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
        chat_dir: std::path::PathBuf,
        client_socket: std::path::PathBuf,
    ) -> Arc<Self> {
        let hub = Self::offline_in(layout, Some(chat_dir), Some(client_socket));
        hub.reconcile(&hub.layout());
        Arc::new(hub)
    }
}
