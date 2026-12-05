//! "Send to agent" from a mockup window: the notes go to the agent that
//! started the window, wherever it runs. An agent of a Sheprd chat gets them
//! as its chat's next prompt, directly; an agent in a Herdr pane, or in a
//! herdr-core or tmux terminal, gets them through the running Sheprd, the
//! way page notes reach it.
use super::{Caller, ErrorCode, Request, Response, caller, notes_daemon, rejected, send};
use crate::{chat::pull_requests, control::NotesTo};
use std::path::{Path, PathBuf};

/// What [`deliver`] says when nothing tells where the agent runs.
const NO_AGENT: &str = "Not started by an agent in a Sheprd chat, a Herdr pane, or a terminal";

/// Sends the user's notes to the agent that started this process. Blocking:
/// call it off the UI thread.
pub(crate) fn send_notes(text: String) -> crate::Result<NotesTo> {
    deliver(
        text,
        crate::chat::notes::caller_chat(),
        caller(None)?,
        crate::chat::notes::prompt,
        to_app,
    )
}

/// Tries the agent's chat first, which takes the notes as the person's
/// next prompt with or without the app. A chat that certainly did not take
/// them, being unreachable or refusing, leaves them to the app when the
/// agent has a pane or terminal it knows; one that may have taken them
/// does not, so they cannot arrive twice.
fn deliver(
    text: String,
    chat: Option<pull_requests::Result<PathBuf>>,
    caller: Caller,
    prompt: impl FnOnce(&Path, &str) -> pull_requests::Result<()>,
    app: impl FnOnce(Caller, String) -> crate::Result<NotesTo>,
) -> crate::Result<NotesTo> {
    let unreached = match chat.map(|chat| chat.and_then(|chat| prompt(&chat, &text))) {
        None => None,
        Some(Ok(())) => return Ok(NotesTo::Agent),
        Some(Err(error)) if error.undelivered() => Some(error),
        Some(Err(error)) => return Err(error.into()),
    };
    if caller.pane_id.is_none() && caller.terminal_id.is_none() {
        return Err(match unreached {
            Some(error) => error.into(),
            None => crate::control::Error::Rejected {
                code: ErrorCode::InvalidRequest,
                message: NO_AGENT.into(),
            }
            .into(),
        });
    }
    app(caller, text)
}

/// Hands the notes to the running app for the agent in the caller's pane
/// or terminal, under the caller's daemon.
fn to_app(mut caller: Caller, text: String) -> crate::Result<NotesTo> {
    caller.daemon_socket = Some(notes_daemon()?);
    match send(&Request::Notes(crate::control::protocol::NotesRequest {
        caller,
        text,
    }))? {
        Response::NotesSent { to } => Ok(to),
        response => Err(rejected(response)),
    }
}

#[cfg(test)]
mod tests;
