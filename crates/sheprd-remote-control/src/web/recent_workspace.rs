//! What the last workspace a phone made here was made with
//! (`control::recent_workspace`) as the daemon holds it, and
//! `PUT /api/v2/new/recent`, a phone's way to say so. Home carries it, so
//! every phone's New Workspace form opens the same way.

use super::{ApiError, Device, Shared, kept::Kept, now_ms};
use crate::control::recent_workspace::RecentWorkspace;
use axum::{Json, extract::State};

pub(crate) type RecentWorkspaces = Kept<RecentWorkspace>;

/// The workspace was made just now, so it is stamped here: phones' clocks
/// differ, and one running behind must not lose to an older workspace.
pub(super) async fn put(
    State(state): State<Shared>,
    _device: Device,
    Json(mut made): Json<RecentWorkspace>,
) -> Result<Json<RecentWorkspace>, ApiError> {
    if !made.is_usable() {
        return Err(ApiError::Invalid("the workspace is not one to remember"));
    }
    let stands = tokio::task::spawn_blocking(move || {
        made.updated_ms = u64::MAX;
        state.recent_workspace.offer(made, now_ms())
    })
    .await
    .map_err(|_| ApiError::Invalid("the request was interrupted"))??;
    Ok(Json(stands))
}
