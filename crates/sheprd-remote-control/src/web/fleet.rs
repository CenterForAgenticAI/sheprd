//! The fleet from a phone (`docs/relay-plan.md`, Fleet, phase 5). Every
//! call needs a paired device's session.
//!
//! - `GET /api/v2/fleet?member=ID`: the fleet as this computer sees it,
//!   and what the phone needs to sign its next operation when `ID` is a
//!   live member: the fleet, its sequence number, and the parents, and for
//!   each Sheprd host it linked, that host's latest record with its CA's
//!   signature and certificate, for the phone to check itself
//!   ([`Linked`]). The phone keeps its own copy of the log and signs on
//!   that (`crates/sheprd-fleet-ffi`), so it reads this for where its
//!   join stands and when to sync.
//! - `POST /api/v2/fleet/sync`: operations the phone signed or carries,
//!   taken like any member's (`Fleet::receive`); the answer is what the
//!   phone lacks (`sync::answer`). Removals flood the fleet as soon as they
//!   land, as from any member.
//! - `POST /api/v2/fleet/join`: a phone's bundle and its join signature,
//!   kept for a person to admit in Sheprd (`fleet::joins`); never admitted
//!   here.
//!
//! Operations are signed by their authors and checked by the log, so
//! nothing a phone posts can grant it what no live member signed.

use super::{ApiError, Device, Shared, render::now_ms};
use crate::control::fleet::{MAX_OP, MemberId, View, phone::Linked, sync};
use crate::fleet::{Fleet, joins::Standing};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

/// Operations one sync may carry.
pub(super) const MAX_SYNC_OPS: usize = 64;
/// Their bytes, decoded.
pub(super) const MAX_SYNC_BYTES: usize = sync::MAX_ANSWER_BYTES;
/// Heads one sync may name.
pub(super) const MAX_HEADS: usize = sync::MAX_HEADS;
/// Body size threshold above which a sync request is treated as a large
/// checkpoint-carrying sync and charged against the per-device checkpoint
/// rate limit before buffering or parsing (`64` ops / `256 KiB` base64url + JSON).
pub(super) const MAX_ORDINARY_SYNC_BODY: usize = 384 * 1024;
/// The largest sync body: its operations (and an optional pruned checkpoint
/// snapshot forwarded by a phone) in base64url, and JSON around them.
pub(super) const MAX_SYNC_BODY: usize = sync::MAX_REQUEST_BYTES;
/// Maximum time allowed to read a sync request body before aborting with
/// `408 Request Timeout` and releasing any large-sync concurrency permit.
pub(super) const SYNC_BODY_TIMEOUT: Duration = Duration::from_secs(15);
/// The largest join body: one bundle and a signature.
pub(super) const MAX_JOIN_BODY: usize = 2 * MAX_OP;

#[derive(Deserialize)]
pub(super) struct StatusQuery {
    /// The phone's member id, hex, once it has one.
    member: Option<String>,
}

/// What `GET /api/v2/fleet` answers.
#[derive(Debug, Default, Serialize)]
pub(super) struct Status {
    /// None while this computer is in no fleet.
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<View>,
    heads: Vec<String>,
    /// Where the member's join stands, when it asked here.
    #[serde(skip_serializing_if = "Option::is_none")]
    join: Option<Standing>,
    /// What the member signs next on, its links, and where hosts are.
    #[serde(flatten)]
    linked: Linked,
}

pub(super) async fn status(
    State(state): State<Shared>,
    _device: Device,
    Query(query): Query<StatusQuery>,
) -> Result<Json<Status>, ApiError> {
    let fleet = fleet(&state)?;
    let member = query
        .member
        .as_deref()
        .map(sync::member)
        .transpose()
        .map_err(crate::fleet::Error::from)?;
    blocking(move || Ok(read(&fleet, member.as_ref(), now_ms()))).await
}

fn read(fleet: &Fleet, member: Option<&MemberId>, now_ms: u64) -> Status {
    let view = crate::fleet::ask::view(fleet);
    let join = member.and_then(|member| {
        fleet
            .joins()
            .pending(member, now_ms)
            .then_some(Standing::Pending)
    });
    let inner = fleet.inner();
    let Some(log) = inner.log.as_ref() else {
        return Status {
            join,
            ..Status::default()
        };
    };
    let live = member.is_some_and(|member| log.is_member(member));
    Status {
        view,
        heads: log.heads().iter().map(ToString::to_string).collect(),
        join: if live { Some(Standing::Member) } else { join },
        linked: Linked::of(log, member, now_ms),
    }
}

pub(super) async fn sync(
    State(state): State<Shared>,
    Device(device): Device,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let fleet = match fleet(&state) {
        Ok(fleet) => fleet,
        Err(error) => return error.into_response(),
    };
    let content_length = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok());
    if content_length.is_some_and(|len| len > MAX_SYNC_BODY) {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    // Bound concurrent large/chunked sync requests BEFORE reading the body so
    // a flood of checkpoint-sized syncs cannot hold many large buffers in
    // memory at once, while letting ordinary <= 384 KiB syncs (revocations,
    // admissions, ops-only syncs) proceed unblocked.
    let needs_large_permit = content_length.is_none_or(|len| len > MAX_ORDINARY_SYNC_BODY);
    let mut permit = if needs_large_permit {
        let Some(permit) = fleet.try_sync_permit() else {
            return ApiError::Auth(crate::auth::Error::RateLimited).into_response();
        };
        Some(permit)
    } else {
        None
    };
    let mut charged_checkpoint = false;
    if content_length.is_some_and(|len| len > MAX_ORDINARY_SYNC_BODY) {
        if !fleet.allow_checkpoint_sync(device.clone(), now_ms()) {
            return ApiError::Auth(crate::auth::Error::RateLimited).into_response();
        }
        charged_checkpoint = true;
    }
    let body_limit = if needs_large_permit {
        MAX_SYNC_BODY
    } else {
        MAX_ORDINARY_SYNC_BODY
    };
    let bytes = match tokio::time::timeout(SYNC_BODY_TIMEOUT, to_bytes(body, body_limit)).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
    };
    if !charged_checkpoint && bytes.len() > MAX_ORDINARY_SYNC_BODY {
        if !fleet.allow_checkpoint_sync(device.clone(), now_ms()) {
            return ApiError::Auth(crate::auth::Error::RateLimited).into_response();
        }
        charged_checkpoint = true;
    }
    let apply: sync::Apply = match serde_json::from_slice(&bytes) {
        Ok(apply) => apply,
        Err(_) => return ApiError::Invalid("invalid fleet sync request").into_response(),
    };
    drop(bytes);
    if apply.checkpoint.is_none() {
        permit.take();
    }
    let _permit = permit;
    if !charged_checkpoint && apply.checkpoint.is_some() {
        if !fleet.allow_checkpoint_sync(device.clone(), now_ms()) {
            return ApiError::Auth(crate::auth::Error::RateLimited).into_response();
        }
        charged_checkpoint = true;
    }
    if apply.ops.len() > MAX_SYNC_OPS || apply.heads.len() > MAX_HEADS {
        return ApiError::Invalid("too many operations in one sync").into_response();
    }
    let heads = match apply.heads() {
        Ok(heads) => heads,
        Err(error) => return ApiError::from(crate::fleet::Error::from(error)).into_response(),
    };
    let ops = match apply.ops() {
        Ok(ops) => ops,
        Err(error) => return ApiError::from(crate::fleet::Error::from(error)).into_response(),
    };
    let checkpoint = match apply.checkpoint_with_admissions() {
        Ok(checkpoint) => checkpoint,
        Err(error) => return ApiError::from(crate::fleet::Error::from(error)).into_response(),
    };
    if ops.iter().map(|op| op.encode().len()).sum::<usize>() > MAX_SYNC_BYTES {
        return ApiError::Invalid("too many operations in one sync").into_response();
    }
    let named = apply.fleet.clone();
    blocking(move || {
        let held = fleet
            .inner()
            .log
            .as_ref()
            .map(|log| log.fleet().to_string());
        // A phone never makes this computer join a fleet: that takes a
        // member's admission and Sheprd's dialog.
        let held = held.ok_or(crate::fleet::Error::NoFleet)?;
        if named.is_some_and(|named| !named.eq_ignore_ascii_case(&held)) {
            return Err(crate::fleet::Error::Log(crate::control::fleet::Error::Fleet).into());
        }
        let now = now_ms();
        let (refused, reasons) = fleet.receive_explained(checkpoint, ops, now)?;
        if refused > 0 {
            tracing::info!(refused, ?reasons, "a phone's fleet operations were refused");
        }
        let inner = fleet.inner();
        let log = inner.log.as_ref().ok_or(crate::fleet::Error::NoFleet)?;
        if !charged_checkpoint
            && log.needs_checkpoint_for(&heads)
            && !fleet.allow_checkpoint_sync(device, now)
        {
            return Err(ApiError::Auth(crate::auth::Error::RateLimited));
        }
        // Why, so the phone can say more than that something failed.
        let mut applied = sync::Applied {
            reasons,
            ..sync::answer(log, &heads, refused)
        };
        if let Some(cp) = applied.checkpoint.take() {
            applied.checkpoint = Some(Box::new(
                cp.with_admissions(fleet.retained_admissions_encoded(&inner, log)),
            ));
        }
        Ok(applied)
    })
    .await
    .into_response()
}

/// `POST /api/v2/fleet/join`: a phone's bundle, base64url, and its
/// signature over the fleet id and the bundle.
#[derive(Deserialize)]
pub(super) struct JoinRequest {
    bundle: String,
    signature: String,
}

#[derive(Debug, Serialize)]
pub(super) struct Joined {
    member: String,
    state: Standing,
}

pub(super) async fn join(
    State(state): State<Shared>,
    Device(device): Device,
    Json(request): Json<JoinRequest>,
) -> Result<Json<Joined>, ApiError> {
    let fleet = fleet(&state)?;
    let bundle = sync::bytes(&request.bundle)
        .and_then(|bytes| crate::control::fleet::Bundle::from_bytes(&bytes))
        .map_err(crate::fleet::Error::from)?;
    let signature: [u8; 64] = sync::bytes(&request.signature)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(crate::fleet::Error::Joins(
            crate::fleet::joins::Error::Signature,
        ))?;
    let name = state
        .auth()
        .devices()
        .get(&device)
        .map(|record| record.name.clone())
        .ok_or(ApiError::Unauthorized)?;
    blocking(move || {
        let member = bundle.id();
        let inner = fleet.inner();
        let log = inner.log.as_ref().ok_or(crate::fleet::Error::NoFleet)?;
        let standing = fleet
            .joins()
            .ask(log, bundle, signature, (device, name), now_ms())
            .map_err(crate::fleet::Error::from)?;
        Ok(Joined {
            member: member.to_string(),
            state: standing,
        })
    })
    .await
}

fn fleet(state: &Shared) -> Result<Arc<Fleet>, ApiError> {
    state.fleet.clone().ok_or(ApiError::NotFound)
}

async fn blocking<T: Send + 'static>(
    action: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<Json<T>, ApiError> {
    tokio::task::spawn_blocking(action)
        .await
        .map_err(|_| ApiError::Invalid("the request was interrupted"))?
        .map(Json)
}
