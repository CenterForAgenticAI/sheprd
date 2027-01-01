//! `chat timer`: reads a chat's time limit, or sets or shortens it. A script
//! never gives a chat more time, whoever it claims to be: an agent could run
//! it too, and the limit is there to hold without trusting one.
use super::{
    Caller, ErrorCode, Reply, Response, Watches, in_window, not_found, socket, target_pane,
};
use gpui::App;
use sheprd_chat_protocol::{Command, Rejection, time_limit::TimeLimit};
use std::time::Duration;

fn reply(pane_id: String, limit: Option<TimeLimit>) -> Response {
    Response::Chat {
        reply: Reply::Timer { pane_id, limit },
    }
}

pub(super) fn read(caller: &Caller, pane: Option<String>, cx: &mut App) -> Response {
    in_window(caller, cx, |view, window, cx| {
        let Some(pane_id) = target_pane(caller, pane, view, window, cx) else {
            return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
        };
        match view.chats.pane(&pane_id).filter(|chat| chat.available()) {
            Some(chat) => {
                let limit = chat.session.transcript().time_limit;
                reply(pane_id, limit)
            }
            None => not_found(format!("Pane {pane_id} has no available chat")),
        }
    })
}

/// Answers once the chat's own program took the limit, or refused it.
pub(super) fn set(
    caller: &Caller,
    pane: Option<String>,
    seconds: u32,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let handle = match super::super::window_for(caller, cx) {
        Ok(handle) => handle,
        Err(error) => return incoming.respond(error),
    };
    let sent = handle
        .update(cx, |view, window, cx| {
            let pane = target_pane(caller, pane, view, window, cx).ok_or_else(|| {
                Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane")
            })?;
            let target = view
                .chats
                .pane(&pane)
                .filter(|chat| chat.available())
                .map(|chat| chat.target.clone())
                .ok_or_else(|| not_found(format!("Pane {pane} has no available chat")))?;
            let command = Command::SetTimeLimit {
                seconds: Some(seconds),
                loosen: false,
            };
            view.chat_send_tracked(&pane, &target, command, cx)
                .map(|id| (pane, target, id))
                .map_err(|error| Response::error(ErrorCode::Failed, error.to_string()))
        })
        .unwrap_or_else(|_| Err(Response::error(ErrorCode::NoWindow, "Window closed")));
    let (pane, target, id) = match sent {
        Ok(sent) => sent,
        Err(error) => return incoming.respond(error),
    };
    watches.add(
        incoming,
        Duration::from_secs(10),
        move |cx| {
            handle
                .update(cx, |view, _, _| {
                    let Some(chat) = view
                        .chats
                        .pane_mut(&pane)
                        .filter(|chat| chat.target == target && chat.available())
                    else {
                        return Some(not_found("Chat disconnected".to_owned()));
                    };
                    Some(match chat.session.take_ack(id)? {
                        Some(reason @ (Rejection::TimeLimit | Rejection::Unsupported)) => {
                            Response::error(ErrorCode::Unsupported, reason.to_string())
                        }
                        Some(reason) => Response::error(ErrorCode::Failed, reason.to_string()),
                        None => reply(pane.clone(), chat.session.transcript().time_limit),
                    })
                })
                .unwrap_or_else(|_| Some(Response::error(ErrorCode::NoWindow, "Window closed")))
        },
        Response::error(ErrorCode::Timeout, "Time limit unconfirmed"),
        cx,
    )
}
