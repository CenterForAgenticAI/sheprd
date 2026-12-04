//! `progress`: what an agent reports on the caller's space, shown on its
//! sidebar row. Reports stay in this app; nothing reaches the daemon.
use super::{Source, find};
use crate::{
    SheprdWindow,
    control::protocol::{
        ErrorCode, Response,
        work::{Progress, ProgressInfo, Reply},
    },
    space_progress::{SpaceProgress, clean_label, lapse_after},
};
use gpui::App;
use std::time::Instant;

pub(super) fn status<'a>(view: &SheprdWindow, caller: impl Into<Source<'a>>, cx: &App) -> Response {
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let endpoint = &view.endpoints[found.index];
    let progress = SpaceProgress::of(cx)
        .and_then(|all| all.get(&endpoint.id, &found.workspace.id, Instant::now()))
        .cloned();
    Response::Work {
        reply: Reply::Progress {
            progress: ProgressInfo {
                host: endpoint.label.clone(),
                workspace: found.workspace.label.clone(),
                progress,
            },
        },
    }
}

pub(super) fn set<'a>(
    view: &SheprdWindow,
    caller: impl Into<Source<'a>>,
    progress: Option<Progress>,
    cx: &mut App,
) -> Response {
    let caller = caller.into();
    if let Some(percent) = progress
        .as_ref()
        .and_then(|progress| progress.state.percent())
        .filter(|percent| *percent > 100)
    {
        return Response::error(
            ErrorCode::InvalidRequest,
            format!("Progress is a percent from 0 to 100, not {percent}"),
        );
    }
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let progress = progress.map(|progress| Progress {
        label: progress.label.as_deref().and_then(clean_label),
        ..progress
    });
    let host = view.endpoints[found.index].id.clone();
    let lasts = SpaceProgress::update(cx, |all| {
        all.set(&host, &found.workspace.id, progress, Instant::now())
    });
    if let Some(lasts) = lasts {
        lapse_after(lasts, cx);
    }
    status(view, caller, cx)
}
