//! `chat convert`: moves a terminal agent into a chat.
//!
//! Most of what can refuse a move is read off the UI thread once it has
//! started, so the request parks until the move ends. A script then sees the
//! refusal, and its exit code, rather than a success the window takes back.

use super::{Watches, callers_pane, socket, start_code, window_for};
use crate::{
    chat::ConvertError,
    control::protocol::{
        Caller, ErrorCode, Response,
        chat::{CONVERT_WAIT_SECONDS, Reply},
    },
};
use gpui::App;
use sheprd_client::herdr::convert;
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

/// A move under way, and where its window reports how it ended.
struct Moving {
    agent: String,
    ended: Receiver<Result<(), ConvertError>>,
    pane_id: String,
}

impl Moving {
    /// Starts the move, or says why the window refuses it at once.
    fn start(caller: &Caller, pane: Option<String>, cx: &mut App) -> Result<Self, Response> {
        let pane = pane.or_else(|| callers_pane(caller));
        window_for(caller, cx)?
            .update(cx, |view, _, cx| {
                let (pane_id, agent) = view
                    .convert_to_chat(pane.as_deref())
                    .map_err(|error| refusal(&error))?;
                cx.notify();
                Ok(Self {
                    agent: agent.name().into(),
                    ended: view.report_convert(),
                    pane_id,
                })
            })
            .unwrap_or_else(|_| Err(window_closed()))
    }

    /// The answer once the move has ended; `None` while it goes on.
    fn poll(&self) -> Option<Response> {
        match self.ended.try_recv() {
            Ok(Ok(())) => Some(Response::Chat {
                reply: Reply::Converting {
                    agent: self.agent.clone(),
                    pane_id: self.pane_id.clone(),
                },
            }),
            Ok(Err(error)) => Some(refusal(&error)),
            Err(TryRecvError::Empty) => None,
            // The window went away with the move.
            Err(TryRecvError::Disconnected) => Some(window_closed()),
        }
    }
}

fn window_closed() -> Response {
    Response::error(ErrorCode::NoWindow, "The window closed")
}

fn refusal(error: &ConvertError) -> Response {
    Response::error(convert_code(error), error.to_string())
}

pub(super) fn serve_parked(
    caller: &Caller,
    pane: Option<String>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let moving = match Moving::start(caller, pane, cx) {
        Ok(moving) => moving,
        Err(response) => return incoming.respond(response),
    };
    watches.add(
        incoming,
        Duration::from_secs(CONVERT_WAIT_SECONDS),
        move |_| moving.poll(),
        Response::error(
            ErrorCode::Timeout,
            "The agent is still moving into a chat; the window shows how it ends",
        ),
        cx,
    );
}

/// How an agent that did not move is reported to the caller.
fn convert_code(error: &ConvertError) -> ErrorCode {
    match error {
        ConvertError::Program(error) => start_code(error),
        ConvertError::Convert(
            convert::Error::Line
            | convert::Error::NoArguments(_)
            | convert::Error::NoCoreSession(_)
            | convert::Error::NoSession(_)
            | convert::Error::NoShell(_)
            | convert::Error::Unknown(_)
            | convert::Error::Unsupported(_),
        )
        | ConvertError::Disabled
        | ConvertError::HostProgram(_)
        | ConvertError::NoHome
        | ConvertError::NotReachable => ErrorCode::Unsupported,
        ConvertError::Convert(
            convert::Error::AlreadyChat
            | convert::Error::FolderGone(_)
            | convert::Error::NoAgent
            | convert::Error::NotRunning(_),
        ) => ErrorCode::NotFound,
        ConvertError::AlreadyConverting
        | ConvertError::Claimed
        | ConvertError::Convert(convert::Error::Busy(_)) => ErrorCode::Busy,
        ConvertError::Convert(
            convert::Error::Moved | convert::Error::StillRunning(_) | convert::Error::Stopped,
        )
        | ConvertError::Answer(_)
        | ConvertError::Core(_)
        | ConvertError::Existing(_)
        | ConvertError::NotConnected
        | ConvertError::Remote(_)
        | ConvertError::Stale
        | ConvertError::Type(_)
        | ConvertError::Worker(_) => ErrorCode::Failed,
        #[cfg(feature = "tmux")]
        ConvertError::Tmux(_) => ErrorCode::Failed,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
