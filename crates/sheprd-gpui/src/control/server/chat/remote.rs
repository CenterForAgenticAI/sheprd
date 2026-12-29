//! `chat new` from a terminal on another host, which the remote work labels
//! carry ([`crate::remote_work`]). It is served as the same request from this
//! computer is, for a caller the window derived itself.
use super::{Watches, serve_parked, window_for};
use crate::{
    browser::Scope,
    chat::core_pane::{key_on, parse_key},
    control::protocol::{Call, Caller, ErrorCode, Request, Response, chat::ChatOp},
    core_terminals::Host,
};
use gpui::{App, AsyncApp};
use sheprd_backend::TerminalId;
use sheprd_control_protocol::socket::{Answer, Incoming};
use std::time::Duration;

/// How often a start that waits is looked at, as the control socket does.
const TICK: Duration = Duration::from_millis(50);

/// How long the asking chat may take to load here. Its window may never have
/// shown it, and the new chat copies its agent, settings and report address.
/// Shorter than the 30 seconds the shortest request is kept for.
const LOAD_WAIT: Duration = Duration::from_secs(20);

/// Who asks: a terminal the window drives, never what the request says.
#[derive(Clone, Copy)]
pub(in crate::control::server) struct Asker<'a> {
    pub(in crate::control::server) window: u64,
    /// The terminal's key, which names its host.
    pub(in crate::control::server) pane: &'a str,
    pub(in crate::control::server) scope: &'a Scope,
}

/// The pane a request names, on the asker's own host only: by the key
/// `chat new` prints, or by its ID there, as `t7` or `core:t7`.
fn beside(scope: &Scope, pane: &str) -> Result<String, Response> {
    let own = Host::Remote(scope.clone());
    if pane.starts_with("core@") {
        return match parse_key(pane) {
            Some((host, _)) if host == own => Ok(pane.to_owned()),
            _ => Err(Response::error(
                ErrorCode::NotFound,
                "That pane is not on the caller's host",
            )),
        };
    }
    TerminalId::new(pane.strip_prefix("core:").unwrap_or(pane))
        .map(|terminal| key_on(&own, &terminal))
        .map_err(|_| Response::error(ErrorCode::InvalidRequest, "Invalid pane"))
}

/// The request as its host may ask it: only a new chat, on that host.
fn allowed(scope: &Scope, op: ChatOp) -> Result<ChatOp, Response> {
    match op {
        ChatOp::New {
            agent,
            pane,
            model,
            prompt,
            no_push,
        } => Ok(ChatOp::New {
            agent,
            model,
            pane: pane.map(|pane| beside(scope, &pane)).transpose()?,
            prompt,
            no_push,
        }),
        ChatOp::NewSpace { host: Some(_), .. } => Err(Response::error(
            ErrorCode::Unsupported,
            "--host works only from a terminal on the computer running Sheprd; a terminal on an SSH host starts chats on its own host",
        )),
        op @ ChatOp::NewSpace { .. } => Ok(op),
        _ => Err(Response::error(
            ErrorCode::Unsupported,
            "Only `chat new` works from an SSH host; run the other chat commands on the computer running Sheprd",
        )),
    }
}

/// Waits until the asking chat is loaded, asking its window to attach it
/// before other chats in the background. Starting without it would silently
/// give the new chat default permissions and nobody to report to.
async fn loaded(call: &Call<ChatOp>, incoming: &Incoming, cx: &mut AsyncApp) -> bool {
    let Some(pane) = call.caller.pane_id.as_deref() else {
        return true;
    };
    let timer = cx.background_executor().clone();
    let until = timer.now() + LOAD_WAIT;
    let mut first = true;
    loop {
        let loading = cx.update(|cx| {
            window_for(&call.caller, cx).is_ok_and(|window| {
                window
                    .update(cx, |view, _, _| {
                        let loading = view.core_chat_loading(pane);
                        if loading && first {
                            view.chats.prefer(pane);
                        }
                        loading
                    })
                    .unwrap_or(false)
            })
        });
        if !loading {
            return true;
        }
        if !incoming.is_live() || timer.now() >= until {
            return false;
        }
        first = false;
        timer.timer(TICK).await;
    }
}

/// Starts the chat `op` asks for. The answer comes once it started or could
/// not; dropping it gives up waiting.
pub(in crate::control::server) fn start(
    asker: Asker<'_>,
    op: ChatOp,
    cx: &App,
) -> Result<Answer, Response> {
    let call = Call {
        caller: Caller {
            window: Some(asker.window),
            pane_id: Some(asker.pane.to_owned()),
            ..Caller::default()
        },
        op: allowed(asker.scope, op)?,
    };
    let (incoming, answer) = Incoming::relayed(Request::Chat(call.clone()));
    let timer = cx.background_executor().clone();
    // The window asking is being updated now, and serving updates it again.
    cx.spawn(async move |cx| {
        if !loaded(&call, &incoming, cx).await {
            incoming.respond(Response::error(
                ErrorCode::Timeout,
                "Sheprd could not load the calling chat to copy its settings, so nothing was started; try again",
            ));
            return;
        }
        if !incoming.is_live() {
            return;
        }
        let mut watches = Watches::default();
        cx.update(|cx| serve_parked(call, incoming, &mut watches, cx));
        while !watches.is_empty() {
            timer.timer(TICK).await;
            cx.update(|cx| watches.serve(cx));
        }
    })
    .detach();
    Ok(answer)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
