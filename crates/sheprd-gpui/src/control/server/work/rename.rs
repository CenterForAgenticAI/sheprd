//! `space rename`: names the caller's own space, whichever backend keeps it,
//! or puts a mark such as `auto: ` before its name and takes it off again.
use super::{Source, find, not_found};
use crate::{
    SheprdWindow,
    control::protocol::{
        ErrorCode, Response,
        work::{Reply, SpaceNaming, SpaceRenameInfo},
    },
};
use gpui::{App, Context, Global};
use sheprd_client::Method;
use sheprd_session::saved::MAX_LABEL_CHARS;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long a name asked of Herdr 1 stands in for its snapshot's.
const PENDING: Duration = Duration::from_secs(5);
/// The most names remembered of one space while its renames are pending.
const MAX_KNOWN: usize = 16;

/// Names asked of Herdr 1 that its snapshot may not show yet, by endpoint,
/// boot, and workspace, so a command right after another builds on it.
#[derive(Default)]
struct Pending(HashMap<(String, String, String), Asked>);

impl Global for Pending {}

struct Asked {
    at: Instant,
    /// The names the snapshot may show until the last request lands. Any
    /// other one came from somebody else since, and stands.
    known: Vec<String>,
    latest: String,
}

impl Pending {
    fn name(&self, key: &(String, String, String), shown: &str) -> Option<String> {
        self.0
            .get(key)
            .filter(|asked| {
                asked.at.elapsed() < PENDING && asked.known.iter().any(|name| name == shown)
            })
            .map(|asked| asked.latest.clone())
    }

    fn asked(&mut self, key: (String, String, String), shown: String, label: String) {
        self.0.retain(|_, asked| asked.at.elapsed() < PENDING);
        let asked = self.0.entry(key).or_insert_with(|| Asked {
            at: Instant::now(),
            known: Vec::new(),
            latest: String::new(),
        });
        asked.at = Instant::now();
        for name in [shown, label.clone()] {
            if !asked.known.contains(&name) {
                asked.known.push(name);
            }
        }
        let extra = asked.known.len().saturating_sub(MAX_KNOWN);
        asked.known.drain(..extra);
        asked.latest = label;
    }
}

pub(super) fn rename<'a>(
    view: &mut SheprdWindow,
    caller: impl Into<Source<'a>>,
    naming: &SpaceNaming,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let index = found.index;
    let shown = found.workspace.label.clone();
    let workspace = found.workspace.id.clone();
    let boot_id = found.herdr.map(|herdr| herdr.snapshot.boot_id.clone());
    let key = boot_id.map(|boot_id| (view.endpoints[index].id.clone(), boot_id, workspace.clone()));
    let previous = key
        .as_ref()
        .and_then(|key| pending_name(key, &shown, cx))
        .unwrap_or_else(|| shown.clone());
    let label = naming.apply(&previous);
    if label.is_empty() {
        return Response::error(ErrorCode::InvalidRequest, "A space needs a name");
    }
    // Cut short, a marked name could not be restored by taking the mark off.
    if label != previous && label.chars().count() > MAX_LABEL_CHARS {
        return Response::error(
            ErrorCode::InvalidRequest,
            format!("The name would be longer than {MAX_LABEL_CHARS} characters"),
        );
    }
    let mut info = SpaceRenameInfo {
        workspace,
        label,
        previous,
    };
    // A mark already there, or already gone, leaves automatic naming alone.
    if info.label != info.previous {
        let renamed = match key {
            Some(key) => rename_herdr(view, index, key, shown, &info, cx),
            None => rename_kept(view, index, &mut info, cx),
        };
        if let Err(error) = renamed {
            return error;
        }
    }
    Response::Work {
        reply: Reply::SpaceRenamed { space: info },
    }
}

fn pending_name(key: &(String, String, String), shown: &str, cx: &App) -> Option<String> {
    cx.try_global::<Pending>()?.name(key, shown)
}

fn rename_kept(
    view: &mut SheprdWindow,
    index: usize,
    info: &mut SpaceRenameInfo,
    cx: &mut Context<SheprdWindow>,
) -> Result<(), Response> {
    if crate::browser::is_herdr_app(&info.workspace) {
        return Err(Response::error(
            ErrorCode::Unsupported,
            "The Herdr app names this space; rename it there",
        ));
    }
    let scope = crate::browser::scope(&view.endpoints[index]);
    view.rename_kept_workspace_in(&scope, &info.workspace, &info.label, cx);
    // The store bounds names, so answer with the one it kept.
    info.label = cx
        .try_global::<crate::browser::Store>()
        .and_then(|store| store.kept_workspace(&scope, &info.workspace))
        .map(|kept| kept.label.clone())
        .ok_or_else(|| not_found("The space closed"))?;
    Ok(())
}

/// Asks Herdr 1 for the name; its next snapshot shows it.
fn rename_herdr(
    view: &mut SheprdWindow,
    index: usize,
    key: (String, String, String),
    shown: String,
    info: &SpaceRenameInfo,
    cx: &mut Context<SheprdWindow>,
) -> Result<(), Response> {
    let endpoint = &view.endpoints[index];
    let handle = endpoint.connection.handle.as_ref().ok_or_else(|| {
        Response::error(
            ErrorCode::Busy,
            "Sheprd is not connected to that host right now",
        )
    })?;
    let params = serde_json::json!({"workspace_id": info.workspace, "label": info.label});
    handle
        .request(&key.1, Method::WorkspaceRename, params)
        .map_err(|error| Response::error(ErrorCode::Busy, error.to_string()))?;
    view.note_manual_herdr_rename(&key.0, &key.1, &key.2, cx);
    cx.default_global::<Pending>()
        .asked(key, shown, info.label.clone());
    Ok(())
}
