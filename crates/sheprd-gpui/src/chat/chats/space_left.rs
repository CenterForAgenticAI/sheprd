//! Telling a host's chats that a space there was closed, or its worktree
//! deleted: the chat whose agent made that worktree wakes it with the news.
//! A chat this window is not connected to finds out by itself, later, when
//! the folder is gone.

use super::Chats;
use crate::chat::{Route, discovery};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;
use std::path::{Path, PathBuf};

impl Chats {
    /// How the chats on the host of the Herdr 1 daemon behind `target` are
    /// reached. A socket given by path may lead to another computer, so its
    /// folders are not told to the chats here.
    pub(crate) fn daemon_route(target: &ConnectTarget) -> Option<Route> {
        match target {
            ConnectTarget::Local | ConnectTarget::Session { .. } => Some(Route::Local),
            _ => discovery::remote_route(target),
        }
    }

    /// Tells every attached chat reached by `route` that `space` closed; the
    /// others ignore one that is none of theirs. `open` are the folders of the
    /// host's other spaces.
    pub(crate) fn space_left(
        &mut self,
        route: &Route,
        folder: &str,
        space: Option<&str>,
        open: &[PathBuf],
    ) {
        let folder = Path::new(folder);
        if !folder.has_root() {
            return;
        }
        for pane in &mut self.panes {
            if pane.target.route == *route
                && pane.target.existing.is_none()
                && let Some((_, link)) = &pane.link
            {
                let command = Command::SpaceLeft {
                    folder: folder.to_owned(),
                    open: open.to_vec(),
                    space: space.map(str::to_owned),
                };
                pane.session.tell(command, |message| link.send(message));
            }
        }
    }
}
