//! Signing routes (`crate::signing`): a phone enrolls its key, reads the
//! commits waiting for it, and answers them.

use super::{ApiError, Device, Shared};
use crate::{
    control::signing::{Decided, Decision, Enrolled, Enrollment, Requests},
    signing,
};
use axum::{
    Json,
    extract::{Path, State},
};

pub(super) async fn requests(
    State(state): State<Shared>,
    device: Device,
) -> Result<Json<Requests>, ApiError> {
    blocking(move || signing::pending(&state, &device.0))
        .await
        .map(Json)
}

pub(super) async fn decide(
    State(state): State<Shared>,
    device: Device,
    Path(id): Path<String>,
    Json(decision): Json<Decision>,
) -> Result<Json<Decided>, ApiError> {
    let outcome = blocking(move || signing::decide(&state, &device.0, &id, &decision)).await?;
    Ok(Json(Decided { outcome }))
}

pub(super) async fn enroll(
    State(state): State<Shared>,
    device: Device,
    Json(Enrollment { key }): Json<Enrollment>,
) -> Result<Json<Enrolled>, ApiError> {
    if blocking(move || signing::enroll(&state, &device.0, &key)).await?? {
        Ok(Json(Enrolled { enrolled: true }))
    } else {
        Err(ApiError::Invalid("that is not a P-256 key"))
    }
}

pub(super) async fn forget(
    State(state): State<Shared>,
    device: Device,
) -> Result<Json<Enrolled>, ApiError> {
    blocking(move || signing::forget(&state, &device.0)).await??;
    Ok(Json(Enrolled { enrolled: false }))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ApiError::Invalid("the request was interrupted"))
}
