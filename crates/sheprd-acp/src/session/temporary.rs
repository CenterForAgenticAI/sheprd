//! A temporary chat, such as a finder: it ends by itself once nobody used
//! it for a while, so a search leaves no chat behind to close.

use super::{Flow, Input, Session, Update};
use std::time::{Duration, Instant};

/// How long one stays after it was last used. The agent is told this too
/// (`crate::context`).
pub(crate) const IDLE: Duration = Duration::from_secs(30 * 60);

/// When a temporary chat was last used; unset in any other chat.
#[derive(Debug, Default)]
pub(super) struct Temporary(Option<Instant>);

impl Temporary {
    /// The person did something, or the agent is at work.
    pub(super) fn used(&mut self, now: Instant) {
        if let Some(last) = &mut self.0 {
            *last = now.max(*last);
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.0.map(|last| last + IDLE)
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Ends this chat once it is idle for [`IDLE`].
    pub(crate) fn make_temporary(&mut self, now: Instant) {
        self.temporary.0 = Some(now);
    }

    /// Ends a temporary chat whose time is up, as closing it would. One at
    /// work, or with an answer or a message under way, gets more time.
    pub(crate) fn take_expiry(&mut self, now: Instant) -> Option<Flow> {
        if self.temporary.deadline().is_none_or(|end| now < end) {
            return None;
        }
        let draft = self.transcript.draft.as_ref();
        if self.turn.is_some()
            || !self.asked.is_empty()
            || !self.transcript.queued.is_empty()
            || draft.is_some_and(|draft| !draft.text.trim().is_empty())
        {
            self.temporary.used(now);
            return None;
        }
        Some(self.handle(Input::Shutdown))
    }
}
