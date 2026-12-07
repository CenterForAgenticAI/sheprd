//! A sign-in that waits on the person. Asked to `authenticate` with a Google
//! login, Gemini and Antigravity open a browser page and answer only once
//! the person finishes there, so the chat would show the agent starting and
//! nothing else. A saved login answers at once; past a moment, the chat says
//! what it is waiting for, and how else to sign in.

use std::time::{Duration, Instant};

use acp::v1 as wire;
use sheprd_chat_protocol::{NoticeLevel, Status};

use crate::session::{Pending, Session, Update};

/// How long `authenticate` may take before the chat explains the wait.
pub(super) const EXPLAIN_AFTER: Duration = Duration::from_secs(3);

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
            self.explain_sign_in_at = Some(Instant::now() + EXPLAIN_AFTER);
        }
    }

    /// Says what the chat is waiting for, once, when the agent has not
    /// answered `authenticate` by now.
    pub(super) fn explain_sign_in(&mut self, now: Instant) {
        if self.explain_sign_in_at.is_none_or(|due| now < due) {
            return;
        }
        self.explain_sign_in_at = None;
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
        self.emit(notice);
        self.offer_agent_auth(message);
    }
}
