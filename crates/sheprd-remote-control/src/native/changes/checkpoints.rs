//! `/api/v2/workspaces/{workspace}/checkpoints`: a workspace's agent
//! checkpoints, listed, taken, and restored here on the host with the same
//! scripts and refs the desktop's checkpoints dialog uses
//! (`sheprd_vcs::checkpoint::direct`), so both always agree.

use super::write::{Error, listed};
use crate::web::{ApiError, Device, Shared};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use sheprd_usage::Host;
use sheprd_vcs::checkpoint::{Checkout, Checkpoint, direct, valid_id};
use std::time::{Duration, Instant};

/// The longest label a phone may give a checkpoint.
pub(crate) const MAX_LABEL: usize = 200;
/// Finding the repository is one quick Git call.
const LOOKUP: Duration = Duration::from_secs(15);

/// One checkpoint, newest first in a listing.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Listed {
    pub(crate) id: String,
    /// Unix seconds, on this computer's clock.
    pub(crate) created: i64,
    pub(crate) label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) branch: Option<String>,
    pub(crate) files: u64,
    pub(crate) additions: u64,
    pub(crate) deletions: u64,
}

impl From<Checkpoint> for Listed {
    fn from(checkpoint: Checkpoint) -> Self {
        Self {
            id: checkpoint.id,
            created: checkpoint.created,
            label: checkpoint.label,
            branch: checkpoint.branch,
            files: checkpoint.diff.files,
            additions: checkpoint.diff.additions,
            deletions: checkpoint.diff.deletions,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Listing {
    pub(crate) checkpoints: Vec<Listed>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TakeBody {
    #[serde(default)]
    label: Option<String>,
}

/// A checkpoint taken: `id` is absent when nothing changed since the last.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Taken {
    pub(crate) id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Restored {}

pub(crate) async fn list(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
) -> Result<Json<Listing>, ApiError> {
    let (_, checkout) = checkout(&state, &workspace).await?;
    let checkpoints = blocking(move || direct::list(&checkout, direct::here)).await?;
    Ok(Json(Listing {
        checkpoints: checkpoints.into_iter().map(Listed::from).collect(),
    }))
}

pub(crate) async fn take(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
    Json(body): Json<TakeBody>,
) -> Result<Json<Taken>, ApiError> {
    let label = body.label.unwrap_or_default();
    if label.len() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(ApiError::Invalid(
            "a checkpoint label is one line of at most 200 bytes",
        ));
    }
    let label = match label.trim() {
        "" => "From the phone".to_owned(),
        label => label.to_owned(),
    };
    let (cwd, checkout) = checkout(&state, &workspace).await?;
    let id = claimed(&state, cwd, checkout, move |checkout| {
        direct::create(checkout, &label, direct::here)
    })
    .await?;
    Ok(Json(Taken { id }))
}

pub(crate) async fn restore(
    State(state): State<Shared>,
    _device: Device,
    Path((workspace, id)): Path<(String, String)>,
) -> Result<Json<Restored>, ApiError> {
    if !valid_id(&id) {
        return Err(ApiError::NotFound);
    }
    let (cwd, checkout) = checkout(&state, &workspace).await?;
    claimed(&state, cwd, checkout, move |checkout| {
        direct::restore(checkout, &id, direct::here)
    })
    .await?;
    Ok(Json(Restored {}))
}

/// `workspace`'s folder, and the checkout it shows, found by its
/// repository's common Git folder and its branch, as the desktop names it.
async fn checkout(state: &Shared, workspace: &str) -> Result<(String, Checkout), ApiError> {
    let (cwd, branch) = listed(state, workspace)?;
    let folder = cwd.clone();
    let checkout = blocking(move || {
        let deadline = Instant::now() + LOOKUP;
        let key = sheprd_vcs::git::git(
            &cwd,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            "find the repository",
            deadline,
            &|| false,
        )?;
        Checkout::new(Host::Local, key.trim(), Some(&branch))
            .ok_or(sheprd_vcs::checkpoint::Error::Checkout.into())
    })
    .await
    .map_err(|error| match error {
        // Not a checkout at all, rather than Git failing in one.
        ApiError::GitWrite(Error::Vcs(sheprd_vcs::Error::Git(_))) => Error::NoRepository.into(),
        error => error,
    })?;
    Ok((folder, checkout))
}

/// Runs `work` on `checkout` while no other Git change runs in the
/// workspace's folder `cwd`, which Commit and Push claim too.
async fn claimed<T: Send + 'static>(
    state: &Shared,
    cwd: String,
    checkout: Checkout,
    work: impl FnOnce(&Checkout) -> sheprd_vcs::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let state = state.clone();
    blocking(move || {
        let Some(_claimed) = state.git_writes.claim(&cwd) else {
            return Err(sheprd_vcs::Error::Git(sheprd_vcs::git::Error::Busy));
        };
        work(&checkout)
    })
    .await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> sheprd_vcs::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::Worker)?
        .map_err(|error| Error::Vcs(error).into())
}
