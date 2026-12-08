//! Durable offline share-inbox lifecycle: moves staged `.json` requests into
//! `share-inbox/inflight/` while dispatching, removes them only after delivery
//! succeeds, and preserves failed or malformed jobs under `share-inbox/failed/`
//! while alerting the user in the window.

use super::super::{main_windows, socket};
use crate::{
    control::protocol::{ErrorCode, Response, share::DispatchRequest},
    window::Flash,
};
use gpui::App;
use std::path::{Path, PathBuf};

pub(super) const INFLIGHT_DIR: &str = "inflight";
pub(super) const FAILED_DIR: &str = "failed";

/// One offline inbox job moved into `inflight/` and ready to dispatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StagedInbox {
    pub(super) inflight_path: PathBuf,
    pub(super) request: DispatchRequest,
}

/// Where a share dispatch reports its final [`Response`]: either back over a
/// live control socket, or into the offline inbox lifecycle + window alert.
pub(super) enum DispatchSink {
    Socket(Box<socket::Incoming>),
    Inbox(PathBuf),
}

impl DispatchSink {
    pub(super) fn finish(self, response: Response, cx: &mut App) {
        match self {
            Self::Socket(incoming) => incoming.respond(response),
            Self::Inbox(inflight_path) => finish_inbox_outcome(inflight_path, response, cx),
        }
    }
}

/// Moves any jobs left in `share-inbox/inflight/` from a previous crash back
/// into `share-inbox/` so they are retried once the window comes up.
pub(super) fn recover_inflight(inbox: &Path) {
    let inflight_dir = inbox.join(INFLIGHT_DIR);
    let Ok(entries) = std::fs::read_dir(&inflight_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && let Some(name) = path.file_name()
        {
            let _ = std::fs::rename(&path, inbox.join(name));
        }
    }
}

/// Claims up to 4 pending `.json` files in `inbox` by moving each atomically
/// into `inbox/inflight/` before parsing. Malformed JSON files are quarantined
/// into `inbox/failed/` instead of being silently deleted or retried forever.
pub(super) fn claim_inbox_files(inbox: &Path) -> Vec<StagedInbox> {
    let Ok(entries) = std::fs::read_dir(inbox) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Vec::new();
    }
    let inflight_dir = inbox.join(INFLIGHT_DIR);
    if std::fs::create_dir_all(&inflight_dir).is_err() {
        return Vec::new();
    }
    let mut staged = Vec::new();
    for file in files.into_iter().take(4) {
        let Some(name) = file.file_name() else {
            continue;
        };
        let inflight_path = inflight_dir.join(name);
        if std::fs::rename(&file, &inflight_path).is_err() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&inflight_path) else {
            quarantine_failed(&inflight_path);
            continue;
        };
        match serde_json::from_slice::<DispatchRequest>(&bytes) {
            Ok(request) => staged.push(StagedInbox {
                inflight_path,
                request,
            }),
            Err(_) => {
                tracing::warn!(
                    path = %inflight_path.display(),
                    "Quarantining malformed share inbox file"
                );
                quarantine_failed(&inflight_path);
            }
        }
    }
    staged
}

/// Removes `inflight_path` after successful delivery.
pub(super) fn complete_delivered(inflight_path: &Path) {
    let _ = std::fs::remove_file(inflight_path);
}

/// Moves a failed `inflight_path` into its sibling `failed/` folder so it is
/// never silently lost and can be inspected or retried.
pub(super) fn quarantine_failed(inflight_path: &Path) -> Option<PathBuf> {
    let inflight_dir = inflight_path.parent()?;
    let inbox_dir = inflight_dir.parent()?;
    let name = inflight_path.file_name()?;
    let failed_dir = inbox_dir.join(FAILED_DIR);
    std::fs::create_dir_all(&failed_dir).ok()?;
    let dest = failed_dir.join(name);
    std::fs::rename(inflight_path, &dest).ok()?;
    Some(dest)
}

fn finish_inbox_outcome(inflight_path: PathBuf, response: Response, cx: &mut App) {
    match response {
        Response::Share { .. } => {
            cx.background_executor()
                .spawn(async move {
                    complete_delivered(&inflight_path);
                })
                .detach();
        }
        Response::Error { message, .. } => {
            let notice = format!("Shared task failed: {message}");
            tracing::warn!(path = %inflight_path.display(), error = %message, "Offline share dispatch failed");
            cx.background_executor()
                .spawn(async move {
                    let _ = quarantine_failed(&inflight_path);
                })
                .detach();
            if let Some(window) = main_windows(cx).into_iter().next() {
                let _ = window.update(cx, |view, _, cx| {
                    view.show_flash(Flash::warning(notice), cx);
                });
            }
        }
        _ => {
            cx.background_executor()
                .spawn(async move {
                    let _ = quarantine_failed(&inflight_path);
                })
                .detach();
        }
    }
}

pub(super) fn timeout_response(message: &'static str) -> Response {
    Response::error(ErrorCode::Timeout, message)
}
