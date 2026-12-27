//! Sending nudges on: to this daemon's own `on_pr`, and to the desktop app
//! and the chats through the file they look at (`docs/webhooks-plan.md`).

use super::{Daemon, prs::Polls};
use sheprd_chat_protocol::nudge::{self, Kind, Nudge};

impl Daemon<'_> {
    /// Sends the nudges due at `now`.
    pub(super) fn send_nudges(&mut self, now: i64) {
        let due = self.hooks.nudges.take_due(now);
        if due.is_empty() {
            return;
        }
        self.pr_polls.nudge(&due);
        let Some(rail) = &self.paths.worktree_rail else {
            return;
        };
        let now_ms = u64::try_from(now).unwrap_or_default().saturating_mul(1_000);
        if let Err(error) = nudge::publish(&nudge::dir_beside(rail), due, now_ms) {
            self.log
                .warn(format!("webhooks: could not pass nudges on: {error}"));
        }
    }
}

impl Polls {
    /// Asks sooner about the repositories of `nudges`. A comment changes
    /// nothing `on_pr` fires on.
    pub(super) fn nudge(&mut self, nudges: &[Nudge]) {
        self.nudged.extend(
            nudges
                .iter()
                .filter(|nudge| nudge.kind() != Kind::Comment)
                .map(|nudge| nudge.repo().to_owned()),
        );
    }
}
