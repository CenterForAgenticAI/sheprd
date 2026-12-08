//! A sign-in that waits on the person. Asked to `authenticate` with a Google
//! login, Gemini and Antigravity open a browser page and answer only once
//! the person finishes there, so the chat would show the agent starting and
//! nothing else. A saved login answers at once; past a moment, the chat says
//! what it is waiting for, and how else to sign in. Once sign-in finishes,
//! that notice updates so the person knows they are signed in and when the
//! session is ready.

use std::time::{Duration, Instant};

use acp::v1 as wire;
use sheprd_chat_protocol::{Change, Entry, EntryId, EntryKind, NoticeLevel, Status};

use crate::session::{Pending, Session, Update};

/// How long `authenticate` may take before the chat explains the wait.
pub(super) const EXPLAIN_AFTER: Duration = Duration::from_secs(3);

/// Progress of an interactive browser sign-in wait notice.
#[derive(Debug, Default)]
pub(super) enum State {
    /// Not tracking an interactive browser sign-in.
    #[default]
    Idle,
    /// `authenticate` is in flight; explain the wait once this instant passes.
    Waiting(Instant),
    /// The wait notice at `EntryId` was shown; still waiting for `authenticate`.
    Explained(EntryId),
    /// `authenticate` succeeded and the notice at `EntryId` was updated while
    /// the session opens.
    Opening(EntryId),
}

impl State {
    pub(super) fn next_tick(&self) -> Option<Instant> {
        match self {
            Self::Waiting(due) => Some(*due),
            Self::Idle | Self::Explained(_) | Self::Opening(_) => None,
        }
    }
}

/// Whether an ACP authentication method opens a browser page for interactive
/// sign-in rather than using preconfigured keys or cloud credentials.
fn opens_browser(method: &wire::AuthMethodId) -> bool {
    method.0.starts_with("oauth-")
}

impl<R: FnMut(Update)> Session<R> {
    /// Asks the agent to sign in with `method`, then open or load the
    /// session.
    pub(super) fn authenticate(&mut self, method: wire::AuthMethodId, load_session: bool) {
        self.auth_attempted = true;
        let browser = opens_browser(&method);
        if self.request(
            "authenticate",
            &wire::AuthenticateRequest::new(method),
            Pending::Authenticate { load_session },
        ) && browser
        {
            self.sign_in = State::Waiting(Instant::now() + EXPLAIN_AFTER);
        }
    }

    /// Says what the chat is waiting for, once, when the agent has not
    /// answered `authenticate` by now.
    pub(super) fn explain_sign_in(&mut self, now: Instant) {
        let State::Waiting(due) = self.sign_in else {
            return;
        };
        if now < due {
            return;
        }
        self.sign_in = State::Idle;
        if self.transcript.status != Status::Starting {
            return;
        }
        let waiting = self
            .pending
            .values()
            .any(|pending| matches!(pending, Pending::Authenticate { .. }));
        if !waiting {
            return;
        }
        let agent = &self.config.agent;
        let mut message = format!(
            "{agent} is waiting for you to finish signing in, in the browser page it opened."
        );
        if let Some(hint) = &self.config.login_hint {
            message.push_str(&format!(" If no page opened, {hint}."));
        }
        let notice = self.projector.notice(NoticeLevel::Info, message.clone());
        let id = match &notice {
            Change::Push { entry } => Some(entry.id),
            _ => None,
        };
        self.emit(notice);
        if let Some(id) = id {
            self.sign_in = State::Explained(id);
        }
        self.offer_agent_auth(message);
    }

    /// Updates the wait notice once `authenticate` succeeds, while the session
    /// opens. Silent when sign-in finished before the wait notice was shown.
    pub(super) fn finish_sign_in(&mut self) {
        let State::Explained(id) = std::mem::take(&mut self.sign_in) else {
            return;
        };
        let message = format!("Signed in to {}. Starting session…", self.config.agent);
        if let Some(entry_id) = self.update_sign_in_notice(id, message, true) {
            self.sign_in = State::Opening(entry_id);
        }
    }

    /// Marks the sign-in notice finished once the session is open and ready.
    pub(super) fn sign_in_ready(&mut self) {
        let State::Opening(id) = std::mem::take(&mut self.sign_in) else {
            return;
        };
        let message = format!("Signed in to {}.", self.config.agent);
        self.update_sign_in_notice(id, message, true);
    }

    /// Clears pending sign-in feedback on failure, exit, or harness switch.
    /// If sign-in had already succeeded while opening the session, settles the
    /// notice so it does not stay stuck saying "Starting session…".
    pub(super) fn cancel_sign_in(&mut self) {
        if let State::Opening(id) = std::mem::take(&mut self.sign_in) {
            let message = format!("Signed in to {}.", self.config.agent);
            self.update_sign_in_notice(id, message, false);
        }
    }

    fn update_sign_in_notice(
        &mut self,
        id: EntryId,
        message: String,
        push_if_missing: bool,
    ) -> Option<EntryId> {
        if self
            .transcript
            .entries
            .binary_search_by_key(&id, |entry| entry.id)
            .is_ok()
        {
            self.emit(Change::Replace {
                entry: Entry {
                    id,
                    kind: EntryKind::Notice {
                        answers: Vec::new(),
                        details: None,
                        level: NoticeLevel::Info,
                        text: message,
                    },
                },
            });
            return Some(id);
        }
        if !push_if_missing {
            return None;
        }
        let notice = self.projector.notice(NoticeLevel::Info, message);
        let id = match &notice {
            Change::Push { entry } => Some(entry.id),
            _ => None,
        };
        self.emit(notice);
        id
    }
}
