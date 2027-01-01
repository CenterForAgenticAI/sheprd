//! Notices a new chat that never shows. Typing its line only hands it to the
//! pane's shell, which may drop it or fail to run it, so each start is watched
//! until its pane announces a chat. One that stays silent is reported with a
//! Retry, which starts the same chat in a new tab: the first tab may hold half
//! a command, or a chat that is only slow, and typing there again would feed it.
//! One-use forks must instead be prepared again from their source prompt.

use super::{Error, Starting, TabLocation};
use crate::{
    SheprdWindow,
    chat::discovery,
    i18n::{Localize, fl},
    window::{Flash, FlashAction},
};
use gpui::Context;
use sheprd_client::protocol::ClientShellSnapshot;
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// How long a typed line may take to show its chat, with room for a login
/// shell starting on a busy host.
const WAIT: Duration = Duration::from_secs(10);

/// How long past [`WAIT`] a chat that could not be reported, its host out of
/// sight or unreachable, is still remembered.
const KEPT: Duration = Duration::from_secs(10 * 60);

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
    /// What `snapshot`, the last of the chat's own host while connected, says
    /// of it. While another host is `selected` nothing is reported, and a
    /// Retry must not stay up over it.
    fn seen(&self, selected: bool, snapshot: Option<&ClientShellSnapshot>, now: Instant) -> Seen {
        if self.told && !selected {
            return Seen::Settled;
        }
        if !self.told && now >= self.starting.deadline + KEPT {
            return Seen::Settled;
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
        } else if !snapshot.panes.iter().any(|pane| pane.pane_id == self.pane) {
            Seen::Settled
        } else if selected {
            Seen::Late
        } else {
            Seen::Waiting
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
            FlashAction::UndoChat { .. } => None,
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
        let mut withdrawn = false;
        let mut late = None;
        launched.retain_mut(|chat| {
            let shown = offered.as_deref() == Some(chat.pane.as_str());
            // The user closed its Retry, or a newer flash took its place.
            if chat.told && !shown {
                return false;
            }
            let Some(index) = self
                .endpoints
                .iter()
                .position(|endpoint| endpoint.id == chat.starting.endpoint_id)
            else {
                withdrawn |= shown;
                return false;
            };
            let selected = index == self.selected_endpoint;
            let live = if selected {
                &self.live
            } else {
                &self.endpoints[index].live
            };
            let snapshot = live
                .snapshot
                .as_deref()
                .filter(|_| live.status.is_connected());
            match chat.seen(selected, snapshot, now) {
                Seen::Settled => {
                    withdrawn |= shown;
                    false
                }
                // One Retry shows at a time; the next waits its turn.
                Seen::Late if !chat.told && offered.is_none() && late.is_none() => {
                    chat.told = true;
                    let retryable = !matches!(
                        chat.starting.resume.as_ref().map(|r| &r.session),
                        Some(crate::chat::resume::SessionStart::New(_))
                    );
                    late = Some((chat.starting.agent, chat.pane.clone(), retryable));
                    retryable
                }
                Seen::Late | Seen::Waiting => true,
            }
        });
        self.chats.launched = launched;
        if withdrawn {
            self.dismiss_flash(cx);
        }
        if let Some((agent, pane, retryable)) = late {
            tracing::warn!(%agent, %pane, "A new chat did not show in its tab");
            if !retryable {
                self.show_flash(Flash::warning(fl!("chat-fork-silent")), cx);
                return;
            }
            self.offer_retry(agent, pane, cx);
        }
    }

    pub(in crate::chat) fn offer_retry(
        &mut self,
        agent: sheprd_chat_protocol::Agent,
        pane: String,
        cx: &mut Context<Self>,
    ) {
        self.show_flash(
            Flash::warning(fl!("chat-start-silent", agent = agent.display_name()))
                .with_detail(fl!("chat-start-silent-detail"))
                .with_action(FlashAction::RetryChat { pane }),
            cx,
        );
    }

    /// Starts the chat typed into `pane` again, in a new tab beside it.
    pub(crate) fn retry_chat_start(&mut self, pane: &str, cx: &mut Context<Self>) {
        self.dismiss_flash(cx);
        cx.notify();
        let Some(index) = self.chats.launched.iter().position(|chat| {
            chat.pane == pane
                && chat.starting.endpoint_id == self.endpoints[self.selected_endpoint].id
        }) else {
            return;
        };
        let mut chat = self.chats.launched.remove(index);
        let Some(brief) = chat.starting.brief.clone() else {
            return self.finish_retry(chat, cx);
        };
        // The first program may have read the brief's file, and so deleted it.
        self.show_flash(
            Flash::hint(fl!(
                "chat-home-starting",
                agent = chat.starting.agent.display_name()
            ))
            .sticky(),
            cx,
        );
        let target = self.endpoints[self.selected_endpoint]
            .connection
            .target
            .clone();
        let fresh = cx
            .background_executor()
            .spawn(async move { brief.again(&target, &AtomicBool::new(false)) });
        cx.spawn(async move |this, cx| {
            let fresh = fresh.await;
            let unread = fresh.as_ref().ok().cloned();
            let taken = this.update(cx, |this, cx| match fresh {
                Ok(fresh) => {
                    chat.starting.brief = Some(fresh);
                    this.finish_retry(chat, cx);
                }
                // Brief errors have no localized text yet.
                Err(error) => this.retry_failed(chat, error.to_string(), cx),
            });
            // The window closed meanwhile: no chat will read it.
            if taken.is_err()
                && let Some(brief) = unread
            {
                cx.background_executor()
                    .spawn(async move { brief.discard() })
                    .detach();
            }
        })
        .detach();
    }

    fn finish_retry(&mut self, chat: Launched, cx: &mut Context<Self>) {
        // Its brief may have taken a while to reach the host.
        let here = &self.endpoints[self.selected_endpoint].id;
        let started = if chat.starting.endpoint_id == *here {
            self.start_again(&chat, cx)
        } else {
            Err(Error::NotConnected)
        };
        match started {
            // The status bar says the tab is opening.
            Ok(()) => self.dismiss_flash(cx),
            Err(error) => {
                if let Some(brief) = chat.starting.brief.clone() {
                    cx.background_executor()
                        .spawn(async move { brief.remove() })
                        .detach();
                }
                self.retry_failed(chat, error.localize(), cx);
            }
        }
    }

    /// Says why the retry did not start, and offers it again.
    fn retry_failed(&mut self, mut chat: Launched, error: String, cx: &mut Context<Self>) {
        self.show_flash(
            Flash::warning(fl!("chat-start-failed", error = error)).with_action(
                FlashAction::RetryChat {
                    pane: chat.pane.clone(),
                },
            ),
            cx,
        );
        chat.told = true;
        self.chats.launched.push(chat);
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
