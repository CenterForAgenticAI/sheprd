//! Signing routes (`crate::signing`): a phone enrolls its key, reads the
//! commits waiting for it, and answers them. Also the key all computers
//! share, and whether each commit waits for the person.

use super::{ApiError, Device, Shared};
use crate::{
    control::{
        commit_key::{self, Store, System},
        signing::{self as wire, Decided, Decision, Enrolled, Enrollment, MAX_BODY, Requests},
    },
    signing,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    routing::{get, post, put},
};
use sheprd_client::link::ops::{CommitKeyHeld, CommitKeyMode};
use std::time::Duration;

/// How long a key just made takes at most to reach this computer's agents.
const COPIED: Duration = Duration::from_secs(8);
/// How long to look for one the app did not say it made.
const NOTICED: Duration = Duration::from_secs(2);
/// What the app's program exits with when the app did not answer in time.
const TIMED_OUT: i32 = 7;

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/v2/signing/key", put(enroll).delete(forget))
        .route("/api/v2/signing/requests", get(requests))
        .route("/api/v2/signing/requests/{id}", post(decide))
        .route(
            "/api/v2/signing/shared",
            get(shared).put(choose).post(create).delete(remove),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

/// The shared key here, by its record: no keychain opens for it.
async fn shared(State(state): State<Shared>, _: Device) -> Result<Json<wire::Shared>, ApiError> {
    keep(state, Store::held).await
}

/// The person chose on their phone how commits are signed. The phone
/// tells each computer, and the app passes it on to those it cannot reach.
async fn choose(
    State(state): State<Shared>,
    _: Device,
    Json(mode): Json<CommitKeyMode>,
) -> Result<Json<wire::Shared>, ApiError> {
    keep(state, move |store| {
        store.adopt(mode, super::now_ms()).map(Some)
    })
    .await
}

/// Forgets the key named here, and has this computer's app remove it
/// everywhere. A phone may ask long after the person did, when another key
/// took its place, so it says which one.
async fn remove(
    State(state): State<Shared>,
    _: Device,
    Json(wire::Removal { key }): Json<wire::Removal>,
) -> Result<Json<wire::Shared>, ApiError> {
    keep(state, move |store| {
        store.remove_everywhere(&key, super::now_ms()).map(Some)
    })
    .await
}

/// Has this computer's app make the key where there is none: the app keeps
/// the original and copies it to the fleet.
async fn create(State(state): State<Shared>, _: Device) -> Result<Json<wire::Shared>, ApiError> {
    if state.demo {
        return Err(ApiError::Invalid("the demo makes no key"));
    }
    let program = ["sheprd", "herdr-gpui"]
        .into_iter()
        .find_map(crate::hub::locate)
        .ok_or(ApiError::Invalid("Sheprd's app is not on this computer"))?;
    // It ends by itself within ten seconds, whatever the app does.
    let made = blocking(move || {
        sheprd_client::new_command(program)
            .args(["signing", "create", "--json"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
    });
    let ended = made.await?.ok().and_then(|status| status.code());
    let made = ended == Some(0);
    // The app copies the key here just after it made it, also when it was
    // too slow to say so.
    let until = tokio::time::Instant::now() + if made { COPIED } else { NOTICED };
    loop {
        let shared = keep(state.clone(), Store::held).await?;
        if shared.public.is_some() {
            return Ok(shared);
        }
        if tokio::time::Instant::now() >= until {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Told apart from a refusal: a phone then asks no other computer, which
    // would make a second key.
    Err(match ended {
        Some(0) => ApiError::Unanswered(
            "Sheprd made a key, which has not reached this computer's agents yet",
        ),
        Some(TIMED_OUT) | None => {
            ApiError::Unanswered("Sheprd did not answer in time, and may still make the key")
        }
        Some(_) => {
            ApiError::Invalid("Sheprd did not make a key: check that it is open on this computer")
        }
    })
}

async fn keep(
    state: Shared,
    work: impl FnOnce(&Store<System>) -> Result<Option<CommitKeyHeld>, commit_key::Error>
    + Send
    + 'static,
) -> Result<Json<wire::Shared>, ApiError> {
    let (held, signers) =
        blocking(move || (work(&signing::store(&state)), signing::devices(&state))).await?;
    let held = held.map_err(|error| {
        tracing::warn!(%error, "could not read or change the signing key");
        ApiError::Invalid("this computer could not read or save its signing key")
    })?;
    let shared = held.map_or_else(wire::Shared::default, |held| wire::Shared {
        holds: held.key.protection().is_some(),
        public: held.key.public().map(str::to_owned),
        mode: held.mode,
        signers: Vec::new(),
    });
    Ok(Json(wire::Shared { signers, ..shared }))
}

async fn requests(State(state): State<Shared>, device: Device) -> Result<Json<Requests>, ApiError> {
    blocking(move || signing::pending(&state, &device.0))
        .await
        .map(Json)
}

async fn decide(
    State(state): State<Shared>,
    device: Device,
    Path(id): Path<String>,
    Json(decision): Json<Decision>,
) -> Result<Json<Decided>, ApiError> {
    let outcome = blocking(move || signing::decide(&state, &device.0, &id, &decision)).await?;
    Ok(Json(Decided { outcome }))
}

async fn enroll(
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

async fn forget(State(state): State<Shared>, device: Device) -> Result<Json<Enrolled>, ApiError> {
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
