//! `space closed`: the closed spaces the window's hosts keep, and forgetting
//! them. A closed space is only a way back to a folder, so forgetting one
//! needs no confirmation: no folder, branch, or terminal goes with it, and
//! its row leaving the sidebar is the visible answer. Whether folders exist
//! is checked off the UI thread.
use super::super::{Watches, main_windows, socket, window_for};
use crate::{
    browser::{ClosedProject, Scope, Store},
    control::protocol::{
        Caller, ErrorCode, MAX_MESSAGE, Response,
        work::{
            ClosedFilter, ClosedForget, ClosedSpaceInfo, ClosedSpacePr, Reply,
            closed::CHECK_WAIT_SECONDS,
        },
    },
};
use gpui::App;
use std::{
    collections::HashSet,
    io,
    path::Path,
    sync::mpsc::{TryRecvError, sync_channel},
    time::Duration,
};

/// What the listed spaces of one answer may take, leaving room for the
/// rest of the message.
pub(super) const REPLY_BUDGET: usize = MAX_MESSAGE - 4096;

pub(super) enum Ask {
    List(ClosedFilter),
    Forget(ClosedForget),
}

/// A closed space as the window shows it.
pub(super) struct Row {
    scope: Scope,
    host: String,
    project: ClosedProject,
    /// Whether its folder exists; `None` off this computer, or unknown.
    exists: Option<bool>,
}

pub(super) fn serve(
    caller: Caller,
    ask: Ask,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    if let Err(response) = validate(&ask) {
        incoming.respond(response);
        return;
    }
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => {
            incoming.respond(response);
            return;
        }
    };
    let Ok(mut rows) = handle.read_with(cx, |view, cx| {
        let Some(store) = cx.try_global::<Store>() else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        for endpoint in &view.endpoints {
            let scope = crate::browser::scope(endpoint);
            if !seen.insert(scope.clone()) {
                continue;
            }
            rows.extend(store.closed_projects(&scope).map(|project| Row {
                scope: scope.clone(),
                host: endpoint.label.clone(),
                project: project.clone(),
                exists: None,
            }));
        }
        rows
    }) else {
        incoming.respond(Response::error(ErrorCode::NoWindow, "The window closed"));
        return;
    };
    let folders: Vec<Option<String>> = rows
        .iter()
        .map(|row| row.scope.is_local().then(|| row.project.cwd.clone()))
        .collect();
    let (send, receive) = sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("closed-spaces-check".into())
        .spawn(move || {
            let exists: Vec<Option<bool>> = folders
                .iter()
                .map(|folder| folder.as_deref().and_then(folder_exists))
                .collect();
            let _ = send.send(exists);
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "Could not start the closed spaces check");
        incoming.respond(Response::error(
            ErrorCode::Failed,
            "Could not check the closed spaces' folders",
        ));
        return;
    }
    let mut ask = Some(ask);
    watches.add(
        incoming,
        Duration::from_secs(CHECK_WAIT_SECONDS),
        move |cx| {
            let exists = match receive.try_recv() {
                Ok(exists) => exists,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    return Some(Response::error(
                        ErrorCode::Failed,
                        "Could not check the closed spaces' folders",
                    ));
                }
            };
            for (row, exists) in rows.iter_mut().zip(exists) {
                row.exists = exists;
            }
            Some(answer(&rows, ask.take()?, cx))
        },
        Response::error(
            ErrorCode::Timeout,
            "Timed out checking the closed spaces' folders",
        ),
        cx,
    );
}

/// Whether `folder` exists, or `None` when that cannot be told, as on a
/// volume refusing access. Blocking.
fn folder_exists(folder: &str) -> Option<bool> {
    match std::fs::symlink_metadata(folder) {
        Ok(_) => Some(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

fn answer(rows: &[Row], ask: Ask, cx: &mut App) -> Response {
    let (selected, forget, dry_run) = match &ask {
        Ask::List(filter) => (filtered(rows, filter), false, false),
        Ask::Forget(forget) => match select(rows, forget) {
            Ok(selected) => (selected, true, forget.dry_run),
            Err(response) => return response,
        },
    };
    if forget && !dry_run && !selected.is_empty() {
        let named: Vec<(Scope, String)> = selected
            .iter()
            .map(|row| (row.scope.clone(), row.project.id.clone()))
            .collect();
        Store::update(cx, |store| store.forget_closed_projects(&named));
        // The store is shared, so every window's sidebar loses the rows.
        for handle in main_windows(cx) {
            let _ = handle.update(cx, |_, _, cx| cx.notify());
        }
    }
    let (spaces, omitted) = fitting(selected.into_iter().map(info), REPLY_BUDGET);
    Response::Work {
        reply: Reply::ClosedSpaces {
            spaces,
            forgotten: forget && !dry_run,
            dry_run,
            omitted,
        },
    }
}

/// The leading spaces whose JSON fits `budget` bytes, and how many more were
/// left out, so a long answer still fits one message.
pub(super) fn fitting<T: serde::Serialize>(
    spaces: impl Iterator<Item = T>,
    budget: usize,
) -> (Vec<T>, usize) {
    let (mut kept, mut omitted, mut used) = (Vec::new(), 0, 0_usize);
    for space in spaces {
        let size = serde_json::to_vec(&space).map_or(usize::MAX, |json| json.len() + 1);
        if omitted == 0 && used.saturating_add(size) <= budget {
            used += size;
            kept.push(space);
        } else {
            omitted += 1;
        }
    }
    (kept, omitted)
}

/// Refuses a request naming nothing to forget, or both IDs and filters.
pub(super) fn validate(ask: &Ask) -> Result<(), Response> {
    let invalid = |message: &str| Err(Response::error(ErrorCode::InvalidRequest, message));
    let filter = match ask {
        Ask::List(filter) => filter,
        Ask::Forget(forget) => {
            if !forget.ids.is_empty() && (forget.all || !forget.filter.is_empty()) {
                return invalid("Name closed spaces by ID, or by filters, not both");
            }
            if forget.all && !forget.filter.is_empty() {
                return invalid("--all cannot be combined with --gone, --merged, or --repo");
            }
            if forget.ids.is_empty() && forget.filter.is_empty() && !forget.all {
                return invalid(
                    "Name closed spaces by ID, --gone, --merged, --repo PATH, or --all",
                );
            }
            &forget.filter
        }
    };
    if filter
        .repo
        .as_deref()
        .is_some_and(|repo| !Path::new(repo).is_absolute())
    {
        return invalid("--repo needs an absolute path");
    }
    Ok(())
}

/// The rows a forget names: its IDs, every one of which must be known, or
/// those matching its filters (all of them with `all`).
pub(super) fn select<'a>(rows: &'a [Row], forget: &ClosedForget) -> Result<Vec<&'a Row>, Response> {
    if forget.ids.is_empty() {
        return Ok(filtered(rows, &forget.filter));
    }
    let unknown: Vec<&str> = forget
        .ids
        .iter()
        .filter(|id| !rows.iter().any(|row| row.project.id == **id))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        return Err(Response::error(
            ErrorCode::NotFound,
            format!(
                "No closed space {}; `sheprd space closed list` shows their IDs",
                unknown.join(", ")
            ),
        ));
    }
    Ok(rows
        .iter()
        .filter(|row| forget.ids.contains(&row.project.id))
        .collect())
}

/// The rows matching `filter`. A `--repo` naming one closed space's folder
/// stands for that space's whole repository, so its siblings match too.
pub(super) fn filtered<'a>(rows: &'a [Row], filter: &ClosedFilter) -> Vec<&'a Row> {
    let sibling = filter.repo.as_deref().and_then(|repo| {
        let named = rows
            .iter()
            .find(|row| Path::new(&row.project.cwd) == Path::new(repo))?;
        let key = named.project.worktree.as_ref()?.key.clone();
        Some(ClosedFilter {
            repo: Some(key),
            ..filter.clone()
        })
    });
    rows.iter()
        .filter(|row| {
            matches(row, filter)
                || sibling
                    .as_ref()
                    .is_some_and(|sibling| matches(row, sibling))
        })
        .collect()
}

fn matches(row: &Row, filter: &ClosedFilter) -> bool {
    filter
        .repo
        .as_deref()
        .is_none_or(|repo| row.project.in_repository(Path::new(repo)))
        && (!filter.gone || row.exists == Some(false))
        && (!filter.merged
            || row
                .project
                .pr
                .as_ref()
                .is_some_and(|pr| pr.state == crate::pull_request::State::Merged))
}

fn info(row: &Row) -> ClosedSpaceInfo {
    let project = &row.project;
    ClosedSpaceInfo {
        id: project.id.clone(),
        host: row.host.clone(),
        label: project.label.clone(),
        path: project.cwd.clone(),
        exists: row.exists,
        branch: project.branch.clone(),
        repository: project.worktree.as_ref().map(|tree| tree.key.clone()),
        linked: project.worktree.as_ref().is_some_and(|tree| tree.linked),
        pr: project.pr.as_ref().map(|pr| ClosedSpacePr {
            number: pr.number,
            state: pr.state.into(),
            url: pr.url.clone(),
        }),
    }
}

#[cfg(test)]
impl Row {
    pub(super) fn new(scope: Scope, project: ClosedProject, exists: Option<bool>) -> Self {
        Self {
            scope,
            host: "Local".into(),
            project,
            exists,
        }
    }
}

#[cfg(test)]
mod tests;
