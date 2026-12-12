//! `/api/v2/workspaces/{workspace}/checkpoints`: a workspace's agent
//! checkpoints, listed, taken, and restored by the host's checkpoint
//! operations (`crate::ops::checkpoints`), the same ones a desktop's `Link`
//! calls, so a phone and a desktop always agree and share one claim on the
//! checkout.

use super::write::{Error, resolved};
use crate::{
    ops::checkpoints,
    web::{ApiError, Device, Shared},
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use sheprd_client::link::{
    Refusal,
    ops::{Checkout, CheckpointListing, CheckpointRestored, CheckpointTaken},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TakeBody {
    #[serde(default)]
    label: Option<String>,
}

pub(crate) async fn list(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
) -> Result<Json<CheckpointListing>, ApiError> {
    let checkout = checkout(&state, &workspace).await?;
    let listing = blocking(move || checkpoints::list(&checkout)).await?;
    Ok(Json(listing))
}

pub(crate) async fn take(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
    Json(body): Json<TakeBody>,
) -> Result<Json<CheckpointTaken>, ApiError> {
    let label = body.label.unwrap_or_default();
    let label = match label.trim() {
        "" if !label.contains(char::is_control) => "From the phone".to_owned(),
        _ => label,
    };
    let checkout = checkout(&state, &workspace).await?;
    let taken = blocking(move || checkpoints::take(&checkout, &label)).await?;
    Ok(Json(taken))
}

pub(crate) async fn restore(
    State(state): State<Shared>,
    _device: Device,
    Path((workspace, id)): Path<(String, String)>,
) -> Result<Json<CheckpointRestored>, ApiError> {
    if !sheprd_vcs::checkpoint::valid_id(&id) {
        return Err(ApiError::NotFound);
    }
    let checkout = checkout(&state, &workspace).await?;
    let restored = blocking(move || checkpoints::restore(&checkout, &id)).await?;
    Ok(Json(restored))
}

/// The checkout `workspace` shows, named as checkpoints name it, once its
/// folder is checked to be in Git and still on the listed branch.
async fn checkout(state: &Shared, workspace: &str) -> Result<Checkout, ApiError> {
    let resolved = resolved(state, workspace).await?;
    Ok(Checkout {
        repo_key: resolved.common_dir,
        branch: resolved.branch,
    })
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::Worker)?
        .map_err(ApiError::Refused)
}
