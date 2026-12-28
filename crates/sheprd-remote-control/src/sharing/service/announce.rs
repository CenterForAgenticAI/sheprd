//! Tells a chat's program while guests read it live, so its agent takes more
//! care with secrets. The program forgets what a lost connection said, so a
//! new one says it again, and a daemon that dies leaves nothing behind.

use crate::hub::{Chat, Event};
use sheprd_chat_protocol::Command;
use std::{sync::Arc, time::Duration};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

/// How long the program may take to answer before the share goes on or ends
/// without it.
const ANSWER: Duration = Duration::from_secs(5);

/// The chat a live share reads.
pub(crate) struct Source {
    pub(super) chat: Arc<Chat>,
    /// Attached for this share alone, so closed when it ends.
    pub(super) remote: bool,
}

impl Source {
    pub(super) fn close(&self) {
        if self.remote {
            self.chat.close();
        }
    }

    /// Says that `share` runs until `ended` resolves or its sender goes,
    /// then that it does not, and closes a chat attached for it.
    pub(super) async fn announce(self, share: Uuid, tools: bool, mut ended: oneshot::Receiver<()>) {
        let (view, mut events) = self.chat.subscribe();
        let mut connected = view.connected;
        drop(view);
        loop {
            if connected {
                self.tell(share, true, tools).await;
            }
            tokio::select! {
                _ = &mut ended => break,
                again = self.reconnected(&mut events) => {
                    if !again {
                        break;
                    }
                    connected = true;
                }
            }
        }
        self.tell(share, false, tools).await;
        self.close();
    }

    /// Best effort: a program that predates this refuses it, and sharing
    /// never depends on it.
    async fn tell(&self, share: Uuid, on: bool, tools: bool) {
        let command = Command::SetShared { share, on, tools };
        match tokio::time::timeout(ANSWER, self.chat.command(command)).await {
            Ok(Ok(None)) => {}
            Ok(Ok(Some(rejected))) => {
                tracing::debug!(?rejected, "chat program was not told of sharing");
            }
            Ok(Err(error)) => tracing::debug!(%error, "chat program was not told of sharing"),
            Err(_) => tracing::debug!("chat program did not answer about sharing"),
        }
    }

    /// Waits for the next connection to the program; false once the chat
    /// ended for good.
    async fn reconnected(&self, events: &mut broadcast::Receiver<Event>) -> bool {
        loop {
            match events.recv().await {
                Ok(Event::Connection) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    if self.chat.is_closed() {
                        return false;
                    }
                    if self.chat.view().connected {
                        return true;
                    }
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Closed) => return false,
            }
        }
    }
}
