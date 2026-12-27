//! `space rename`: names the caller's own space, whichever backend keeps it,
//! or puts a mark such as `auto: ` before its name and takes it off again.
use super::{Source, find, not_found};
use crate::{
    SheprdWindow,
    control::protocol::{
        ErrorCode, Response,
        work::{Reply, SpaceNaming, SpaceRenameInfo},
    },
    naming::{HerdrSpace, PendingNames},
};
use gpui::Context;
use sheprd_client::Method;
use sheprd_session::saved::MAX_LABEL_CHARS;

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
    let key = boot_id.map(|boot_id| HerdrSpace {
        endpoint: view.endpoints[index].id.clone(),
        boot_id,
        workspace: workspace.clone(),
    });
    let previous = key
        .as_ref()
        .and_then(|key| cx.try_global::<PendingNames>()?.name(key, &shown))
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
    // A mark already there, or already gone, leaves automatic naming alone. A
    // name still pending is asked for again, in case another client undid it.
    if info.label != info.previous || info.label != shown {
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
    key: HerdrSpace,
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
        .request(&key.boot_id, Method::WorkspaceRename, params)
        .map_err(|error| Response::error(ErrorCode::Busy, error.to_string()))?;
    view.note_asked_herdr_rename(key, shown, info.label.clone(), cx);
    Ok(())
}
