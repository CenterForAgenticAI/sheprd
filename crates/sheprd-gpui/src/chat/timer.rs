//! A chat's time limit in the desktop app: what the person picked, shown at
//! once, until the chat's program answers. That program keeps the limit and
//! stops the agent itself; nothing here has to stay open for it.

use super::chats::ChatPane;
use crate::{SheprdWindow, i18n::Localize};
use gpui::Context;
use sheprd_chat_protocol::{Command, CommandId, time_limit::TimeLimit};

/// The times offered, in minutes.
pub(crate) const CHOICES: [u32; 6] = [15, 30, 60, 120, 240, 480];
/// What one click adds to a running limit, in seconds.
pub(crate) const MORE: u32 = 15 * 60;

#[derive(Debug, Default)]
pub(crate) struct Timer {
    /// Whether the times to choose from show.
    pub(crate) picking: bool,
    /// The change sent, until the program answers it.
    asked: Option<(CommandId, Option<TimeLimit>)>,
}

impl ChatPane {
    /// The limit to show: the one just picked, else the program's.
    pub(crate) fn time_limit(&self) -> Option<TimeLimit> {
        match self.timer.asked {
            Some((_, limit)) => limit,
            None => self.session.transcript().time_limit,
        }
    }

    /// Whether the chat's program can stop it on time: one that runs T3, or
    /// an older one, does not say so.
    pub(crate) fn takes_timer(&self) -> bool {
        let transcript = self.session.transcript();
        !transcript.read_only && transcript.commands.iter().any(|c| c.name == "timer")
    }

    /// Lets go of a change the program answered; whether it did. The
    /// session shows why one was refused.
    pub(super) fn settle_timer(&mut self) -> bool {
        let Some((id, _)) = self.timer.asked else {
            return false;
        };
        let answered = self.session.take_ack(id).is_some();
        if answered {
            self.timer.asked = None;
        }
        answered
    }
}

impl SheprdWindow {
    pub(super) fn toggle_chat_timer(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.timer.picking = !pane.timer.picking;
            cx.notify();
        }
    }

    /// The person has the chat in `pane_id` stopped `seconds` from now, or
    /// lets it run on.
    pub(super) fn set_chat_timer(
        &mut self,
        pane_id: &str,
        seconds: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        pane.timer.picking = false;
        let sent = pane.send(Command::SetTimeLimit {
            seconds,
            loosen: true,
        });
        match sent {
            Ok(id) => {
                pane.error = None;
                let limit = seconds.map(|seconds| TimeLimit {
                    ends_ms: super::now_ms() + u64::from(seconds) * 1000,
                    reached: false,
                });
                pane.timer.asked = Some((id, limit));
            }
            Err(error) => pane.error = Some(error.localize()),
        }
        cx.notify();
    }
}
