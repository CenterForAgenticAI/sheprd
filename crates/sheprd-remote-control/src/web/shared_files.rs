//! Only an authenticated device can fetch a file published on this host,
//! or open an install link for a shared iOS app (`crate::relay::install`).
use super::{ApiError, Device, Shared};
use crate::app::shared_files;
use axum::Json;
use axum::{
    body::Body,
    extract::{Path, State},
    http::header,
    response::{IntoResponse as _, Response},
};
use tokio::io::AsyncReadExt as _;

pub(super) async fn download(
    _: Device,
    State(state): State<Shared>,
    Path(key): Path<String>,
) -> Result<Response, ApiError> {
    let path = shared_files::resolve(state.auth().state_dir(), &key).ok_or(ApiError::NotFound)?;
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let meta = file.metadata().await.map_err(|_| ApiError::NotFound)?;
    if !shared_files::available(&meta) {
        return Err(ApiError::NotFound);
    }
    let chunks = futures_lite::stream::try_unfold(file.take(meta.len()), |mut file| async move {
        let mut bytes = vec![0; 64 * 1024];
        let n = file.read(&mut bytes).await?;
        bytes.truncate(n);
        Ok::<_, std::io::Error>((n != 0).then_some((bytes, file)))
    });
    Ok((
        [
            (header::CONTENT_LENGTH, meta.len().to_string()),
            (header::CONTENT_TYPE, "application/octet-stream".into()),
            (header::CONTENT_DISPOSITION, "attachment".into()),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        Body::from_stream(chunks),
    )
        .into_response())
}

/// Opens the install link of a shared `.ipa`, on the nearest relay that
/// serves them, and says where it is: the phone opens its `install` URL
/// and iOS takes it from there.
pub(super) async fn install(
    _: Device,
    State(state): State<Shared>,
    Path(key): Path<String>,
) -> Result<Json<crate::control::InstallLink>, ApiError> {
    use crate::relay::install::{Refusal, open};
    let opening = state.clone();
    tokio::task::spawn_blocking(move || {
        // Not under the auth lock: opening may wait for a relay, whose
        // listener reads the devices to start.
        let state_dir = opening.auth().state_dir().to_owned();
        open(&state_dir, opening.relay.as_deref(), &key)
    })
    .await
    .map_err(|_| ApiError::NotFound)?
    .map(Json)
    .map_err(|refusal| match refusal {
        Refusal::Gone => ApiError::NotFound,
        Refusal::NotAnApp(why) => {
            tracing::info!(%why, "a shared file has no install link");
            ApiError::Invalid("this file is not an iOS app that can be installed")
        }
        Refusal::NoRelay => ApiError::Invalid(
            "none of this computer's relays serves install links: turn them on (--install-links on) on a relay it listens on",
        ),
    })
}
