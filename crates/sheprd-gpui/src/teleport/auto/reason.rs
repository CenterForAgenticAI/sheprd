//! Why an automatic move did not happen, for the person and for the chat
//! that asked for it.

use super::Stay;
use crate::{
    i18n::{errors::Localize, fl},
    teleport::{Error, text, ui::NoRoom},
};

#[derive(Debug)]
pub(crate) enum Reason {
    /// The limits the person set, or a host's load, say so.
    Stay(Stay),
    /// The person did not list the host the agent named.
    NotAllowed {
        host: String,
    },
    /// An agent in the worktree works, and the move was not to wait.
    Working,
    /// The agents were not idle, or no window showed their host, in time.
    Expired,
    /// The chat that asked, or its worktree, is no longer there.
    ChatGone,
    Cancelled,
    NoRoom(NoRoom),
    Failed {
        error: Error,
        /// The host that may hold a new worktree nothing uses.
        copy_on: Option<String>,
    },
}

impl Reason {
    pub(super) fn failed(error: Error, copy_on: Option<String>) -> Self {
        match error {
            Error::Cancelled if copy_on.is_none() => Self::Cancelled,
            error => Self::Failed { error, copy_on },
        }
    }

    /// The same for an agent. What a host's script printed stays out of it:
    /// it is untrusted, and an agent would read it as Sheprd's words.
    pub(crate) fn for_agent(&self) -> String {
        self.text(plain)
    }

    fn text(&self, error: impl Fn(&Error) -> String) -> String {
        match self {
            Self::Stay(stay) => stay.localize(),
            Self::NotAllowed { host } => {
                fl!("teleport-auto-not-allowed", host = host.as_str())
            }
            Self::Working => fl!("teleport-auto-working"),
            Self::Expired => fl!("teleport-auto-expired"),
            Self::ChatGone => fl!("teleport-auto-chat-gone"),
            Self::Cancelled => fl!("teleport-auto-cancelled"),
            Self::NoRoom(room) => room.localize(),
            Self::Failed {
                error: failed,
                copy_on: None,
            } => error(failed),
            Self::Failed {
                error: failed,
                copy_on: Some(host),
            } => fl!(
                "teleport-auto-copy-left",
                error = error(failed),
                host = host.as_str()
            ),
        }
    }
}

impl Localize for Reason {
    fn localize(&self) -> String {
        self.text(Localize::localize)
    }
}

/// `error` for an agent, in its chat or in what a command answers.
pub(super) fn plain(error: &Error) -> String {
    match error {
        Error::Script { step, .. } | Error::Tmux { step, .. } | Error::Decode { step, .. } => {
            fl!("teleport-auto-failed-step", step = text::step(Some(*step)))
        }
        Error::LeftBehind { cause, .. } | Error::SessionWorkspaceLeftBehind { cause, .. } => {
            plain(cause)
        }
        Error::Work(_) | Error::Arrival(_) | Error::LocalFile(_) => fl!("teleport-auto-failed"),
        error => error.localize(),
    }
}
