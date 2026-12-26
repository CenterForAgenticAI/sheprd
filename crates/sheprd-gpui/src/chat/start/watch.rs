//! Notices a new chat that never shows. Typing its line only hands it to the
//! pane's shell, which may drop it or fail to run it, so each start is watched
//! until its pane announces a chat. One that stays silent is reported with a
//! Retry, which starts the same chat in a new tab: the first tab may hold half
//! a command, or a chat that is only slow, and typing there again would feed it.

use super::{Error, Starting, TabLocation};
use crate::{
    SheprdWindow,
    chat::discovery,
    i18n::{Localize, fl},
    window::{Flash, FlashAction},
};
use gpui::Context;
use sheprd_client::protocol::ClientShellSnapshot;
use std::time::{Duration, Instant};

/// How long a typed line may take to show its chat, with room for a login
/// shell starting on a busy host.
const WAIT: Duration = Duration::from_secs(10);

/// A new chat whose line was typed into `pane`.
#[derive(Debug)]
pub(crate) struct Launched {
    /// What it was started with; its deadline is now the chat's to show by.
    starting: Starting,
    pane: String,
    /// Whether the user was told it did not show.
    told: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Waiting,
    Late,
    /// The chat shows, or its pane is gone: nothing is left to retry.
    Settled,
}

impl Launched {
    /// What `snapshot`, of the selected host `here`, says of the chat. Another
    /// host's snapshot says nothing, but a Retry must not stay up over it.
    fn seen(&self, here: &str, snapshot: Option<&ClientShellSnapshot>, now: Instant) -> Seen {
        if self.starting.endpoint_id != here {
            return if self.told {
                Seen::Settled
            } else {
                Seen::Waiting
            };
        }
        let Some(snapshot) = snapshot else {
            return Seen::Waiting;
        };
        let shows = snapshot
            .agents
            .iter()
            .any(|agent| agent.pane_id == self.pane && discovery::holds_chat(&agent.tokens));
        if shows || snapshot.boot_id != self.starting.boot {
            Seen::Settled
        } else if now < self.starting.deadline {
            Seen::Waiting
        } else if snapshot.panes.iter().any(|pane| pane.pane_id == self.pane) {
            Seen::Late
        } else {
            Seen::Settled
        }
    }
}

impl SheprdWindow {
    pub(super) fn watch_chat_start(&mut self, mut starting: Starting, pane: String) {
        starting.deadline = Instant::now() + WAIT;
        self.chats.launched.push(Launched {
            starting,
            pane,
            told: false,
        });
    }

    /// The pane whose chat the flash up now offers to retry.
    fn retry_offered(&self) -> Option<&str> {
        match self.flash.as_ref()?.0.action.as_ref()? {
            FlashAction::RetryChat { pane } => Some(pane),
        }
    }

    /// Runs every tick: forgets the chats that showed, taking back a Retry
    /// offered for one that was only slow, and reports one that did not.
    pub(in crate::chat) fn poll_launched_chats(&mut self, cx: &mut Context<Self>) {
        if self.chats.launched.is_empty() {
            return;
        }
        let now = Instant::now();
        let offered = self.retry_offered().map(str::to_owned);
        let mut launched = std::mem::take(&mut self.chats.launched);
        let here = &self.endpoints[self.selected_endpoint].id;
        let snapshot = self
            .live
            .snapshot
            .as_deref()
            .filter(|_| self.live.status.is_connected());
        let mut withdrawn = false;
        let mut late = None;
        launched.retain_mut(|chat| {
            let shown = offered.as_deref() == Some(chat.pane.as_str());
            // The user closed its Retry, or a newer flash took its place.
            if chat.told && !shown {
                return false;
            }
            match chat.seen(here, snapshot, now) {
                Seen::Settled => {
                    withdrawn |= shown;
                    false
                }
                // One Retry shows at a time; the next waits its turn.
                Seen::Late if !chat.told && offered.is_none() && late.is_none() => {
                    chat.told = true;
                    late = Some((chat.starting.agent, chat.pane.clone()));
                    true
                }
                Seen::Late | Seen::Waiting => true,
            }
        });
        self.chats.launched = launched;
        if withdrawn {
            self.dismiss_flash(cx);
        }
        if let Some((agent, pane)) = late {
            tracing::warn!(%agent, %pane, "A new chat did not show in its tab");
            self.show_flash(
                Flash::warning(fl!("chat-start-silent", agent = agent.display_name()))
                    .with_detail(fl!("chat-start-silent-detail"))
                    .with_action(FlashAction::RetryChat { pane }),
                cx,
            );
        }
    }

    /// Starts the chat typed into `pane` again, in a new tab beside it.
    pub(crate) fn retry_chat_start(&mut self, pane: &str, cx: &mut Context<Self>) {
        self.dismiss_flash(cx);
        let Some(index) = self.chats.launched.iter().position(|chat| {
            chat.pane == pane
                && chat.starting.endpoint_id == self.endpoints[self.selected_endpoint].id
        }) else {
            return;
        };
        let chat = self.chats.launched.remove(index);
        if let Err(error) = self.start_again(&chat, cx) {
            self.show_flash(
                Flash::warning(fl!("chat-start-failed", error = error.localize())).with_action(
                    FlashAction::RetryChat {
                        pane: chat.pane.clone(),
                    },
                ),
                cx,
            );
            self.chats.launched.push(chat);
        }
        cx.notify();
    }

    fn start_again(&mut self, chat: &Launched, cx: &mut Context<Self>) -> Result<(), Error> {
        let Launched { starting, pane, .. } = chat;
        let start = |this: &mut Self| {
            let location = match &starting.reopen {
                Some((_, tab)) => TabLocation::Reopen(tab),
                None => TabLocation::Beside(Some(pane)),
            };
            this.start_chat_at(starting.agent, location, starting.carry.as_ref(), true)
        };
        self.chats.brief = starting.brief.clone();
        self.chats.creator = starting.creator.clone();
        self.chats.home.task = starting.task.clone();
        let started = match &starting.resume {
            Some(resume) => {
                resume.release_claim(starting.deadline, cx);
                self.with_resume(resume.clone(), cx, |this, _| start(this))
            }
            None => start(self),
        };
        self.chats.brief = None;
        self.chats.creator = None;
        self.chats.home.task = None;
        started
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
