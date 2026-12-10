//! `space close`: closes spaces the app keeps on the caller's host, as each
//! one's menu Close does, from another space's terminal. The caller's own
//! space never closes this way, and one with an agent working or waiting on
//! the person only with `--force`.
use super::{find, in_window};
use crate::SheprdWindow;
use crate::control::{
    protocol::{
        Caller, ErrorCode, Response,
        work::{MAX_CLOSE_SPACES, Reply, SpaceCloseInfo, SpaceCloseOutcome},
    },
    server::tabs::finished::busy_terminals,
};
use gpui::{App, Context, Window};

pub(super) fn close(
    caller: &Caller,
    ids: &[String],
    force: bool,
    dry_run: bool,
    cx: &mut App,
) -> Response {
    if ids.is_empty() || ids.len() > MAX_CLOSE_SPACES {
        return Response::error(
            ErrorCode::InvalidRequest,
            format!("Name 1 to {MAX_CLOSE_SPACES} spaces to close"),
        );
    }
    in_window(caller, cx, |view, window, cx| {
        close_in(view, caller, ids, force, dry_run, window, cx)
    })
}

/// Closes each of `ids` that `view` keeps on the caller's host, in order,
/// answering what happened to each.
pub(super) fn close_in(
    view: &mut SheprdWindow,
    caller: &Caller,
    ids: &[String],
    force: bool,
    dry_run: bool,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let index = found.index;
    let own = found.workspace.id;
    let scope = crate::browser::scope(&view.endpoints[index]);
    let mut spaces = Vec::with_capacity(ids.len());
    for id in ids {
        let kept = cx
            .try_global::<crate::browser::Store>()
            .is_some_and(|store| store.kept_workspace(&scope, id).is_some());
        let label = view
            .sessions(index)
            .core
            .as_ref()
            .and_then(|core| core.workspace(id))
            .map(|workspace| workspace.label.clone());
        let busy = if kept && *id != own && !force {
            busy_terminals(view, &scope, id, cx)
        } else {
            Vec::new()
        };
        let outcome = if !kept {
            SpaceCloseOutcome::NotFound
        } else if *id == own {
            SpaceCloseOutcome::Caller
        } else if !busy.is_empty() {
            SpaceCloseOutcome::Busy
        } else if dry_run {
            SpaceCloseOutcome::WouldClose
        } else {
            view.close_kept_workspace_in(&scope, id, window, cx);
            SpaceCloseOutcome::Closed
        };
        spaces.push(SpaceCloseInfo {
            workspace: id.clone(),
            label,
            outcome,
            busy,
        });
    }
    Response::Work {
        reply: Reply::SpacesClosed { spaces, dry_run },
    }
}
