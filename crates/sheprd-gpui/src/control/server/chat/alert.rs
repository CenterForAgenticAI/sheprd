//! `chat alert`: asks for an alert when a pane's agent finishes, or cancels
//! or dismisses it.
use super::{Caller, ErrorCode, Reply, Response, caller_endpoint, in_window, not_found};
use crate::{
    SheprdWindow,
    browser::scope,
    chat::core_pane,
    control::protocol::app::Switch,
    core_terminals::Host,
    finish_alerts::{Asked, FinishAlerts},
};
use gpui::{App, Context, Window};
use sheprd_backend::TerminalId;

pub(super) fn set(caller: &Caller, switch: Switch, pane: Option<String>, cx: &mut App) -> Response {
    in_window(caller, cx, |view, window, cx| {
        let Some((index, pane)) = named_pane(caller, pane, view, window, cx) else {
            return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
        };
        let unwatchable = || not_found(format!("Pane {pane} runs no agent this window can watch"));
        let Some(target) = view.named_target(index, &pane) else {
            return unwatchable();
        };
        let waits = FinishAlerts::waits(cx, &target);
        let on = switch.apply(waits);
        let asked = match (on, waits) {
            (true, true) => Asked::Waits,
            (true, false) => view.set_finish_alert(target, true, cx),
            // Off also dismisses one already finished, whose agent may have
            // exited since.
            (false, _) if FinishAlerts::holds(cx, &target) || view.runs_agent(&target, cx) => {
                view.set_finish_alert(target, false, cx)
            }
            (false, _) => Asked::NotRunning,
        };
        let alert = match asked {
            Asked::Waits => true,
            Asked::Cancelled => false,
            Asked::NotRunning => return unwatchable(),
            Asked::Full => {
                return Response::error(
                    ErrorCode::Failed,
                    "Too many alerts wait already; cancel one first",
                );
            }
        };
        Response::Chat {
            reply: Reply::Alert {
                pane_id: pane,
                alert,
            },
        }
    })
}

/// The pane a request names, and the host its ID is looked up on: the
/// caller's own, which the window may show in the background, as another
/// host repeats the same IDs. With no pane named or called from, the focused
/// one.
fn named_pane(
    caller: &Caller,
    pane: Option<String>,
    view: &SheprdWindow,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Option<(usize, String)> {
    let home = caller_endpoint(view, caller).unwrap_or(view.selected_endpoint);
    if let Some(pane) = pane.or_else(|| caller.pane_id.clone()) {
        return Some((home, pane));
    }
    if let Some(terminal) = &caller.terminal_id {
        let terminal = TerminalId::new(terminal.as_str()).ok()?;
        let host = Host::of(&scope(view.endpoints.get(home)?));
        return Some((home, core_pane::key_on(&host, &terminal)));
    }
    let focused = view.focused_core_key(window, cx).or_else(|| {
        let snapshot = view.live.snapshot.as_ref()?;
        snapshot.focused_pane_id.clone()
    })?;
    Some((view.selected_endpoint, focused))
}
