//! `/api/v2/workspaces/{workspace}/checkpoints`: a workspace's agent
//! checkpoints, listed, taken, and restored by the host's checkpoint
//! operations (`crate::ops::checkpoints`), the same ones a desktop's `Link`
//! calls, so a phone and a desktop always agree.

use super::write::{Error, listed};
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
    Refusal, RefusalKind,
    ops::{Checkout, CheckpointListing, CheckpointRestored, CheckpointTaken},
};
use std::time::{Duration, Instant};

/// Finding the repository is one quick Git call.
const LOOKUP: Duration = Duration::from_secs(15);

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
    let (_, checkout) = checkout(&state, &workspace).await?;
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
    let (cwd, checkout) = checkout(&state, &workspace).await?;
    let taken = claimed(&state, cwd, move || checkpoints::take(&checkout, &label)).await?;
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
    let (cwd, checkout) = checkout(&state, &workspace).await?;
    let restored = claimed(&state, cwd, move || checkpoints::restore(&checkout, &id)).await?;
    Ok(Json(restored))
}

/// `workspace`'s folder, and the checkout it shows, named by its
/// repository's common Git folder and its branch, as the desktop names it.
async fn checkout(state: &Shared, workspace: &str) -> Result<(String, Checkout), ApiError> {
    let (cwd, branch) = listed(state, workspace)?;
    let folder = cwd.clone();
    let key = tokio::task::spawn_blocking(move || {
        sheprd_vcs::git::git(
            &cwd,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            "find the repository",
            Instant::now() + LOOKUP,
            &|| false,
        )
    })
    .await
    .map_err(|_| Error::Worker)?
    // Not a checkout at all, rather than Git failing in one.
    .map_err(|_| Error::NoRepository)?;
    let checkout = Checkout {
        repo_key: key.trim().to_owned(),
        branch,
    };
    Ok((folder, checkout))
}

/// Runs `work` while no other Git change runs in the workspace's folder
/// `cwd`, which Commit and Push claim too.
async fn claimed<T: Send + 'static>(
    state: &Shared,
    cwd: String,
    work: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Result<T, ApiError> {
    let state = state.clone();
    blocking(move || {
        let Some(_claimed) = state.git_writes.claim(&cwd) else {
            return Err(Refusal::new(
                RefusalKind::Busy,
                "another Git change is running in this workspace",
            ));
        };
        work()
    })
    .await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::Worker)?
        .map_err(ApiError::Refused)
}
