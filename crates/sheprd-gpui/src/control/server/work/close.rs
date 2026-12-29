//! `space list` and `space close`: lists the spaces the app keeps on the
//! caller's host, Git or not, and closes them, as each one's menu Close
//! does, from another space's terminal. The caller's own
//! space never closes this way, and one with an agent working or waiting on
//! the person only with `--force`.
use super::{
    closed::{REPLY_BUDGET, fitting},
    find, in_window,
};
use crate::SheprdWindow;
use crate::control::{
    protocol::{
        Caller, ErrorCode, Response,
        work::{KeptSpaceInfo, MAX_CLOSE_SPACES, Reply, SpaceCloseInfo, SpaceCloseOutcome},
    },
    server::tabs::finished::{busy_terminals, terminals},
};
use gpui::{App, Context, Window};

/// Every space `view` keeps on the caller's host, in the user's order: the
/// IDs [`close`] takes, the caller's own marked. Those past what one
/// message carries are counted in `omitted` instead.
pub(super) fn list(view: &SheprdWindow, caller: &Caller, cx: &App) -> Response {
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let own = found.workspace.id.clone();
    let scope = crate::browser::scope(&view.endpoints[found.index]);
    let (spaces, omitted) = cx
        .try_global::<crate::browser::Store>()
        .map(|store| {
            fitting(
                store
                    .kept_workspaces(&scope)
                    .map(|workspace| KeptSpaceInfo {
                        workspace: workspace.id.clone(),
                        label: workspace.label.clone(),
                        path: workspace.cwd.clone(),
                        own: workspace.id == own,
                    }),
                REPLY_BUDGET,
            )
        })
        .unwrap_or_default();
    Response::Work {
        reply: Reply::KeptSpaces { spaces, omitted },
    }
}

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
        let (mut path, mut panes) = (None, Vec::new());
        let outcome = if !kept {
            SpaceCloseOutcome::NotFound
        } else if *id == own {
            SpaceCloseOutcome::Caller
        } else if !busy.is_empty() {
            SpaceCloseOutcome::Busy
        } else if dry_run {
            SpaceCloseOutcome::WouldClose
        } else {
            path = (cx.try_global::<crate::browser::Store>())
                .and_then(|store| store.kept_workspace(&scope, id))
                .map(|workspace| workspace.cwd.clone());
            panes = terminals(view, &scope, id, cx, |_| true);
            view.close_kept_workspace_in(&scope, id, window, cx);
            SpaceCloseOutcome::Closed
        };
        spaces.push(SpaceCloseInfo {
            workspace: id.clone(),
            label,
            outcome,
            busy,
            path,
            panes,
        });
    }
    Response::Work {
        reply: Reply::SpacesClosed { spaces, dry_run },
    }
}
