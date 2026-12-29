//! Telling a host's chats that a space there was closed, or its worktree
//! deleted: the chat whose agent made that worktree wakes it with the news.
//! A chat this window is not connected to finds out by itself, later, when
//! the folder is gone.

use super::Chats;
use crate::chat::{Route, discovery};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;
use std::path::Path;

impl Chats {
    /// Tells every attached chat on the host behind `target`; the others
    /// ignore a folder that is none of theirs.
    pub(crate) fn space_left(&mut self, target: &ConnectTarget, folder: &str) {
        let folder = Path::new(folder);
        let route = match target {
            ConnectTarget::Local | ConnectTarget::Session { .. } => Some(Route::Local),
            _ => discovery::remote_route(target),
        };
        let Some(route) = route.filter(|_| folder.has_root()) else {
            return;
        };
        for pane in &mut self.panes {
            if pane.target.route == route
                && pane.target.existing.is_none()
                && let Some((_, link)) = &pane.link
            {
                let command = Command::SpaceLeft {
                    folder: folder.to_owned(),
                };
                pane.session.tell(command, |message| link.send(message));
            }
        }
    }
}
