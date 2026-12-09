//! The HTML fragments the shell swaps into its view, each behind a session.

use super::{
    ApiError, Device, Shared,
    render::{self, Folders, Lists, now_ms},
};
use crate::hub::{Layout, Summary};
use axum::{
    extract::{Path, Query, State},
    response::Html,
};
use maud::{Markup, html};
use serde::Deserialize;
use std::{collections::HashMap, path::Path as FsPath};

/// The most folders one project root lists.
const MAX_FOLDERS: usize = 60;
/// The most project roots the form lists.
const MAX_ROOTS: usize = 8;
/// Folders in the home folder where projects are usually kept, offered as
/// roots when they exist, so a computer whose workspaces are all in its
/// home folder still has somewhere to make a project.
const USUAL_ROOTS: [&str; 6] = ["code", "src", "Developer", "Projects", "dev", "repos"];

/// Every chat's row now.
pub(super) fn summaries(state: &Shared, layout: &Layout) -> HashMap<String, Summary> {
    layout
        .chats()
        .filter_map(|chat| {
            state
                .hub
                .chat(&chat.pane)
                .map(|link| (chat.pane.clone(), link.summary()))
        })
        .collect()
}

/// Home or the board, rendered from the state now; also the number of
/// agents wanting the user, for the app badge.
pub(super) fn lists(state: &Shared, board: bool) -> (Markup, usize) {
    let layout = state.hub.layout();
    let summaries = summaries(state, &layout);
    let pull_requests = state.pull_requests.borrow();
    let lists = Lists {
        computer: &state.computer,
        layout: &layout,
        summaries: &summaries,
        now_ms: now_ms(),
        indicators: state.look.indicators(),
        pull_requests: Some(&pull_requests),
    };
    let markup = if board {
        render::board(&lists)
    } else {
        render::home(&lists)
    };
    (markup, state.attention().len())
}

pub(super) async fn home(State(state): State<Shared>, _device: Device) -> Html<String> {
    state.hub.wake_for_phone();
    searchable(lists(&state, false).0)
}

pub(super) async fn board(State(state): State<Shared>, _device: Device) -> Html<String> {
    searchable(lists(&state, true).0)
}

/// Lists between the search field and its empty result; the stream
/// replaces only the lists.
fn searchable(lists: Markup) -> Html<String> {
    Html(html! { (render::search()) (lists) (render::no_match()) }.into_string())
}

pub(super) async fn chat(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
) -> Result<Html<String>, ApiError> {
    let layout = state.hub.layout();
    let (workspace, row) = layout.chat(&pane).ok_or(ApiError::NotFound)?;
    let link = state.hub.chat(&pane).ok_or(ApiError::NotFound)?;
    state.mark_opened(&layout, &pane);
    let (machine, display) = active_live_for(&state, &layout.boot, &pane, &workspace.id);
    Ok(Html(
        render::chat_with_live(
            workspace,
            row,
            &link.view(),
            now_ms(),
            machine.as_ref(),
            display.as_ref(),
        )
        .into_string(),
    ))
}

/// Resolves the live target for `pane`, preferring direct pane bindings (VM or
/// remote/Android display) before falling back to a VM open in `workspace_id`.
pub(super) fn active_live_for(
    state: &Shared,
    boot: &str,
    pane: &str,
    workspace_id: &str,
) -> (
    Option<crate::control::machines::MachineSession>,
    Option<crate::control::displays::DisplaySession>,
) {
    let machines = state.machines.borrow();
    if machines.boot_id == boot
        && let Some(direct) = machines
            .machines
            .iter()
            .find(|m| m.panes.iter().any(|p| p == pane))
            .cloned()
    {
        return (Some(direct), None);
    }
    if let Some(display) = active_display_for(state, boot, pane) {
        return (None, Some(display));
    }
    if machines.boot_id == boot
        && let Some(workspace_vm) = machines
            .machines
            .iter()
            .find(|m| m.workspaces.iter().any(|w| w == workspace_id))
            .cloned()
    {
        return (Some(workspace_vm), None);
    }
    (None, None)
}

pub(super) fn active_display_for(
    state: &Shared,
    boot: &str,
    pane: &str,
) -> Option<crate::control::displays::DisplaySession> {
    let sessions = state.displays.borrow();
    if sessions.boot_id != boot {
        return None;
    }
    sessions
        .displays
        .iter()
        .find(|d| d.panes.iter().any(|p| p == pane))
        .cloned()
}

pub(super) async fn history(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
) -> Result<Html<String>, ApiError> {
    let link = state.hub.chat(&pane).ok_or(ApiError::NotFound)?;
    Ok(Html(render::chat_history(&link.view()).into_string()))
}

pub(super) async fn new_workspace(
    State(state): State<Shared>,
    _device: Device,
) -> Result<Html<String>, ApiError> {
    let layout = state.hub.layout();
    let folders = tokio::task::spawn_blocking(move || folders(&layout))
        .await
        .map_err(|_| ApiError::Folder)?;
    Ok(Html(render::new_workspace(&folders).into_string()))
}

#[derive(Deserialize)]
pub(super) struct NewChatQuery {
    workspace: String,
}

pub(super) async fn new_chat(
    State(state): State<Shared>,
    _device: Device,
    Query(query): Query<NewChatQuery>,
) -> Result<Html<String>, ApiError> {
    let layout = state.hub.layout();
    let workspace = layout
        .workspace(&query.workspace)
        .ok_or(ApiError::NotFound)?;
    Ok(Html(render::new_chat(workspace).into_string()))
}

pub(super) async fn settings(State(state): State<Shared>, _device: Device) -> Html<String> {
    Html(render::devices(&state.computer, &state.origins(), &state.fingerprint).into_string())
}

/// The folders a new workspace may start in: the home folder, those
/// workspaces use, and the folders beside them (their parents are the
/// project roots). Blocking: it reads directories.
pub(crate) fn folders(layout: &Layout) -> Folders {
    let home = sheprd_client::local_path::home_dir()
        .filter(|home| home.is_absolute())
        .and_then(|home| home.to_str().map(str::to_owned));
    folders_in(layout, home)
}

/// [`folders`] with `home` as the home folder. A workspace there is in no
/// project, so its parent, which holds other users' homes, is no project
/// root; nor is any other folder holding the home folder, however a
/// workspace names it. The usual project folders in the home folder are
/// roots when they exist, even before a workspace uses one.
pub(super) fn folders_in(layout: &Layout, home: Option<String>) -> Folders {
    let mut recent: Vec<String> = Vec::new();
    for workspace in &layout.workspaces {
        if !workspace.cwd.is_empty() && !recent.contains(&workspace.cwd) {
            recent.push(workspace.cwd.clone());
        }
    }
    let home_path = home.as_deref().map(FsPath::new);
    let holds_home = |root: &FsPath| home_path.is_some_and(|home| home.starts_with(root));
    let mut roots: Vec<(String, Vec<String>)> = Vec::new();
    let offer = |root: &str, roots: &mut Vec<(String, Vec<String>)>, keep_empty: bool| {
        if roots.len() >= MAX_ROOTS
            || roots
                .iter()
                .any(|(known, _)| FsPath::new(known) == FsPath::new(root))
        {
            return;
        }
        let children = children(FsPath::new(root));
        if keep_empty || !children.is_empty() {
            roots.push((root.to_owned(), children));
        }
    };
    for folder in &recent {
        if let Some(parent) = FsPath::new(folder)
            .parent()
            .and_then(|parent| parent.to_str())
            && !parent.is_empty()
            && parent != "/"
            && !holds_home(FsPath::new(parent))
        {
            offer(parent, &mut roots, false);
        }
    }
    if let Some(home) = home_path {
        for name in USUAL_ROOTS {
            let root = home.join(name);
            if root.is_dir()
                && let Some(root) = root.to_str()
            {
                offer(root, &mut roots, true);
            }
        }
    }
    Folders {
        home,
        recent,
        roots,
    }
}

/// The visible folders directly in `root`, sorted, at most [`MAX_FOLDERS`].
fn children(root: &FsPath) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut folders: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|entry| entry.path().to_str().map(str::to_owned))
        .take(MAX_FOLDERS * 4)
        .collect();
    folders.sort();
    folders.truncate(MAX_FOLDERS);
    folders
}
