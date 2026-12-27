//! Only an authenticated device can fetch a file published on this host,
//! or open an install link for a shared iOS app (`crate::relay::install`).
use crate::app::shared_files;
use crate::web::{
    ApiError, Device, Shared,
    byte_range::{self, Wanted},
};
use axum::Json;
use axum::{
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse as _, Response},
};
use std::io::SeekFrom;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};

pub(super) async fn download(
    _: Device,
    State(state): State<Shared>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let path = shared_files::resolve(state.auth().state_dir(), &key).ok_or(ApiError::NotFound)?;
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let meta = file.metadata().await.map_err(|_| ApiError::NotFound)?;
    if !shared_files::available(&meta) {
        return Err(ApiError::NotFound);
    }
    Ok(attachment(file, meta.len(), &headers, ()))
}

/// `file` as a download, or the one range of it `headers` ask for. Keeps
/// `guard`, such as a workspace read permit, until the transfer finishes or
/// is cancelled.
pub(crate) fn attachment(
    file: tokio::fs::File,
    size: u64,
    headers: &HeaderMap,
    guard: impl Send + 'static,
) -> Response {
    let (status, start, length) = match byte_range::wanted(headers, size) {
        Wanted::Whole => (StatusCode::OK, 0, size),
        Wanted::Part { start, length } => (StatusCode::PARTIAL_CONTENT, start, length),
        Wanted::Outside => {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response();
        }
    };
    let chunks = futures_lite::stream::try_unfold(
        (file.take(length), start, guard),
        |(mut file, skip, guard)| async move {
            if skip > 0 {
                file.get_mut().seek(SeekFrom::Start(skip)).await?;
            }
            let mut bytes = vec![0; 64 * 1024];
            let n = file.read(&mut bytes).await?;
            bytes.truncate(n);
            Ok::<_, std::io::Error>((n != 0).then_some((bytes, (file, 0, guard))))
        },
    );
    let mut response = (
        status,
        [
            (header::CONTENT_LENGTH, length.to_string()),
            (header::CONTENT_TYPE, "application/octet-stream".into()),
            (header::CONTENT_DISPOSITION, "attachment".into()),
            (header::CACHE_CONTROL, "no-store".into()),
            (header::ACCEPT_RANGES, "bytes".into()),
        ],
        Body::from_stream(chunks),
    )
        .into_response();
    if status == StatusCode::PARTIAL_CONTENT
        && let Ok(range) =
            HeaderValue::from_str(&format!("bytes {start}-{}/{size}", start + length - 1))
    {
        response.headers_mut().insert(header::CONTENT_RANGE, range);
    }
    response
}

/// Opens the install link of a shared `.ipa` or `.apk`, on the nearest
/// relay that serves them, and says where it is.
pub(super) async fn install(
    _: Device,
    State(state): State<Shared>,
    Path(key): Path<String>,
) -> Result<Json<crate::relay::install::PhoneInstall>, ApiError> {
    use crate::relay::install::{Refusal, open};
    let opening = state.clone();
    tokio::task::spawn_blocking(move || {
        open(&opening, &key)
    })
    .await
    .map_err(|_| ApiError::NotFound)?
    .map(Json)
    .map_err(|refusal| match refusal {
        Refusal::Gone => ApiError::NotFound,
        Refusal::NotAnApp(why) => {
            tracing::info!(%why, "a shared file has no install link");
            ApiError::Invalid("this file is not an iOS or Android app that can be installed")
        }
        Refusal::Full => ApiError::Invalid(
            "this computer names as many devices as a relay takes, leaving no room for an install link: revoke one to make room",
        ),
        Refusal::NoRelay => ApiError::Invalid(
            "none of this computer's relays serves install links: turn them on (--install-links on) on a relay it listens on",
        ),
    })
}
