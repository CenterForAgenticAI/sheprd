//! Live virtual machine sessions in `Home`, and `GET /api/v2/machines/{name}/frame`:
//! low-bandwidth, conditional raw-JPEG frames fetched on demand from Sheprd,
//! with short-TTL caching and in-flight coalescing so multiple phones share one
//! guest capture and idle screens cost 0 image bytes (`304 Not Modified`).

use super::model::Home;
use crate::{
    control::{
        changes::AskId,
        machines::{
            FrameAnswer, FrameAsk, FrameFailure, MAX_FRAME_JPEG_BYTES, MAX_HASH_BYTES,
            MachineSession, MachineSessions, normalize_quality, normalize_width,
        },
    },
    web::{Device, Shared},
};
use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::broadcast;

/// Most frame asks queued or in flight at once across all phones.
const MAX_WAITING: usize = 16;
/// How long after Sheprd was last heard from it counts as open for frames.
const OPEN_FOR: Duration = Duration::from_secs(12);
/// How long a captured frame is reused across concurrent/rapid viewers.
const CACHE_TTL: Duration = Duration::from_millis(200);
/// Maximum cached frames kept in memory across all VMs and size buckets.
const MAX_CACHED_FRAMES: usize = 16;
/// How long a phone's frame HTTP request waits for Sheprd to answer.
const FRAME_WAIT: Duration = Duration::from_secs(12);
/// Maximum JPEG pixel width/height and total pixels accepted by the daemon
/// before caching or serving to phones.
const MAX_JPEG_DIMENSION: u32 = 4_096;
const MAX_JPEG_PIXELS: u64 = 4_096 * 2_560;

/// One active virtual machine, as a phone lists it in `Home`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Machine {
    pub(crate) name: String,
    pub(crate) os: String,
    pub(crate) state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) host_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) panes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) workspaces: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) action_seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_action: Option<String>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl Machine {
    fn of(session: &MachineSession) -> Self {
        Self {
            name: session.name.clone(),
            os: session.os.clone(),
            state: session.state.clone(),
            host: session.host.clone(),
            host_id: session.host_id.clone(),
            panes: session.panes.clone(),
            workspaces: session.workspaces.clone(),
            action_seq: session.action_seq,
            last_action: session.last_action.clone(),
        }
    }
}

impl Home {
    /// Lists active VMs when Sheprd sent them for the layout of `boot`.
    pub(crate) fn list_machines(&mut self, sessions: &MachineSessions, boot: &str) {
        if sessions.boot_id != boot {
            return;
        }
        self.machines = sessions.machines.iter().map(Machine::of).collect();
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct CacheKey {
    name: String,
    host: Option<String>,
    width: u32,
    quality: u8,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct FlightKey {
    cache: CacheKey,
    since: Option<String>,
}

#[derive(Clone)]
struct CachedFrame {
    hash: String,
    width: u32,
    height: u32,
    jpeg: Arc<[u8]>,
    captured_at: Instant,
}

#[derive(Clone)]
enum ResolvedFrame {
    Image {
        hash: String,
        width: u32,
        height: u32,
        jpeg: Arc<[u8]>,
    },
    Unchanged {
        hash: String,
        width: u32,
        height: u32,
    },
    Failed(FrameFailure),
}

struct InFlight {
    id: AskId,
    cache: CacheKey,
    tx: broadcast::Sender<ResolvedFrame>,
}

#[derive(Default)]
pub(crate) struct Mailbox {
    arrived: Condvar,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    seen: Option<Instant>,
    queued: VecDeque<FrameAsk>,
    in_flight: HashMap<FlightKey, InFlight>,
    by_id: HashMap<AskId, FlightKey>,
    cache: HashMap<CacheKey, CachedFrame>,
}

impl Mailbox {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn seen(&self) {
        self.inner().seen = Some(Instant::now());
    }

    /// Waits up to `wait` for queued frame asks from phones and returns them
    /// immediately as soon as any arrive.
    pub(crate) fn take(&self, wait: Duration) -> Vec<FrameAsk> {
        let mut inner = self.inner();
        inner.seen = Some(Instant::now());
        if inner.queued.is_empty() {
            let (guard, _) = self
                .arrived
                .wait_timeout(inner, wait)
                .unwrap_or_else(PoisonError::into_inner);
            inner = guard;
            inner.seen = Some(Instant::now());
        }
        inner.queued.drain(..).collect()
    }

    /// Delivers Sheprd's answer for `id`, caching decoded JPEG bytes and waking
    /// every phone waiting on that capture.
    pub(crate) fn answer(&self, id: AskId, answer: FrameAnswer) {
        let mut inner = self.inner();
        inner.seen = Some(Instant::now());
        let Some(flight_key) = inner.by_id.remove(&id) else {
            return;
        };
        let Some(flight) = inner.in_flight.remove(&flight_key) else {
            return;
        };
        let resolved = match answer {
            FrameAnswer::Failed { failure } => ResolvedFrame::Failed(failure),
            FrameAnswer::Frame {
                hash,
                width,
                height,
                jpeg: None,
            } => ResolvedFrame::Unchanged {
                hash,
                width,
                height,
            },
            FrameAnswer::Frame {
                hash,
                width,
                height,
                jpeg: Some(encoded),
            } => match base64::engine::general_purpose::STANDARD.decode(encoded) {
                Ok(bytes)
                    if !bytes.is_empty()
                        && bytes.len() <= MAX_FRAME_JPEG_BYTES
                        && jpeg_dimensions_safe(&bytes) =>
                {
                    let jpeg: Arc<[u8]> = Arc::from(bytes);
                    let now = Instant::now();
                    if inner.cache.len() >= MAX_CACHED_FRAMES
                        && !inner.cache.contains_key(&flight.cache)
                        && let Some(oldest) = inner
                            .cache
                            .iter()
                            .min_by_key(|(_, entry)| entry.captured_at)
                            .map(|(k, _)| k.clone())
                    {
                        inner.cache.remove(&oldest);
                    }
                    inner.cache.insert(
                        flight.cache,
                        CachedFrame {
                            hash: hash.clone(),
                            width,
                            height,
                            jpeg: jpeg.clone(),
                            captured_at: now,
                        },
                    );
                    ResolvedFrame::Image {
                        hash,
                        width,
                        height,
                        jpeg,
                    }
                }
                _ => ResolvedFrame::Failed(FrameFailure::Unavailable),
            },
        };
        let _ = flight.tx.send(resolved);
    }

    fn request(
        &self,
        name: String,
        host: Option<String>,
        width: u32,
        quality: u8,
        since: Option<String>,
    ) -> Result<RequestState, FrameFailure> {
        let mut inner = self.inner();
        let now = Instant::now();
        let cache_key = CacheKey {
            name: name.clone(),
            host: host.clone(),
            width,
            quality,
        };
        if let Some(cached) = inner.cache.get(&cache_key)
            && now.saturating_duration_since(cached.captured_at) <= CACHE_TTL
        {
            if since.as_deref() == Some(cached.hash.as_str()) {
                return Ok(RequestState::Immediate(ResolvedFrame::Unchanged {
                    hash: cached.hash.clone(),
                    width: cached.width,
                    height: cached.height,
                }));
            }
            return Ok(RequestState::Immediate(ResolvedFrame::Image {
                hash: cached.hash.clone(),
                width: cached.width,
                height: cached.height,
                jpeg: cached.jpeg.clone(),
            }));
        }
        if !inner
            .seen
            .is_some_and(|seen| now.saturating_duration_since(seen) < OPEN_FOR)
        {
            return Err(FrameFailure::Unavailable);
        }
        let flight_key = FlightKey {
            cache: cache_key.clone(),
            since: since.clone(),
        };
        if let Some(existing) = inner.in_flight.get(&flight_key) {
            return Ok(RequestState::Wait(existing.tx.subscribe()));
        }
        if inner.in_flight.len() >= MAX_WAITING {
            return Err(FrameFailure::Unavailable);
        }
        inner.next = inner.next.wrapping_add(1);
        let id = AskId(inner.next);
        let (tx, rx) = broadcast::channel(1);
        inner.in_flight.insert(
            flight_key.clone(),
            InFlight {
                id,
                cache: cache_key,
                tx,
            },
        );
        inner.by_id.insert(id, flight_key);
        inner.queued.push_back(FrameAsk {
            id,
            name,
            host,
            width,
            quality,
            since,
        });
        self.arrived.notify_one();
        Ok(RequestState::Wait(rx))
    }

    fn prune_timed_out(
        &self,
        name: &str,
        host: &Option<String>,
        width: u32,
        quality: u8,
        since: &Option<String>,
    ) {
        let mut inner = self.inner();
        let key = FlightKey {
            cache: CacheKey {
                name: name.to_owned(),
                host: host.clone(),
                width,
                quality,
            },
            since: since.clone(),
        };
        if let Some(flight) = inner.in_flight.get(&key)
            && flight.tx.receiver_count() == 0
        {
            let id = flight.id;
            inner.in_flight.remove(&key);
            inner.by_id.remove(&id);
            inner.queued.retain(|ask| ask.id != id);
        }
    }
}

#[cfg(test)]
impl Mailbox {
    /// Keeps cached frames fresh however slowly the test goes on.
    pub(crate) fn hold_cache(&self) {
        let later = Instant::now() + Duration::from_secs(3600);
        for cached in self.inner().cache.values_mut() {
            cached.captured_at = later;
        }
    }
}

enum RequestState {
    Immediate(ResolvedFrame),
    Wait(broadcast::Receiver<ResolvedFrame>),
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct FrameQuery {
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    quality: Option<u8>,
    #[serde(default)]
    since: Option<String>,
}

/// `GET /api/v2/machines/{name}/frame?host=<id>&width=640&quality=55&since=<hash>`:
/// returns raw JPEG bytes (`200 OK`) or `304 Not Modified` (0 bytes) when the
/// screen has not changed since `since` / `If-None-Match`.
pub(crate) async fn frame(
    State(state): State<Shared>,
    Device(_): Device,
    Path(name): Path<String>,
    headers: HeaderMap,
    Query(query): Query<FrameQuery>,
) -> Response {
    let requested_host = query
        .host
        .filter(|h| !h.is_empty() && h.len() <= 256 && !h.chars().any(char::is_control));
    let boot = state.hub.layout().boot.clone();
    let resolved_host = {
        let sessions = state.machines.borrow();
        if sessions.boot_id != boot {
            None
        } else {
            sessions
                .find(&name, requested_host.as_deref())
                .map(|session| session.host_id.clone())
        }
    };
    let Some(host) = resolved_host else {
        return error_response(StatusCode::NOT_FOUND, "that virtual machine is not active");
    };
    let width = normalize_width(query.width);
    let quality = normalize_quality(query.quality);
    let since = query
        .since
        .or_else(|| {
            headers
                .get(header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok())
                .map(|raw| raw.trim().trim_matches('"').to_owned())
        })
        .filter(|h| !h.is_empty() && h.len() <= MAX_HASH_BYTES && !h.chars().any(char::is_control));

    let pending = match state.machine_frames.request(
        name.clone(),
        host.clone(),
        width,
        quality,
        since.clone(),
    ) {
        Ok(RequestState::Immediate(resolved)) => resolved,
        Ok(RequestState::Wait(mut rx)) => match tokio::time::timeout(FRAME_WAIT, rx.recv()).await {
            Ok(Ok(resolved)) => resolved,
            _ => {
                drop(rx);
                state
                    .machine_frames
                    .prune_timed_out(&name, &host, width, quality, &since);
                return error_response(
                    StatusCode::GATEWAY_TIMEOUT,
                    "timed out waiting for a virtual machine frame",
                );
            }
        },
        Err(failure) => return failure_response(failure),
    };

    match pending {
        ResolvedFrame::Unchanged {
            hash,
            width,
            height,
        } => {
            let mut response = StatusCode::NOT_MODIFIED.into_response();
            attach_frame_headers(response.headers_mut(), &hash, width, height);
            response
        }
        ResolvedFrame::Image {
            hash,
            width,
            height,
            jpeg,
        } => {
            let mut response = (
                [(header::CONTENT_TYPE, "image/jpeg")],
                Body::from(jpeg.to_vec()),
            )
                .into_response();
            attach_frame_headers(response.headers_mut(), &hash, width, height);
            response
        }
        ResolvedFrame::Failed(failure) => failure_response(failure),
    }
}

fn attach_frame_headers(headers: &mut HeaderMap, hash: &str, width: u32, height: u32) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{hash}\"")) {
        headers.insert(header::ETAG, etag);
    }
    if let Ok(w) = HeaderValue::from_str(&width.to_string()) {
        headers.insert("x-sheprd-screen-width", w);
    }
    if let Ok(h) = HeaderValue::from_str(&height.to_string()) {
        headers.insert("x-sheprd-screen-height", h);
    }
}

fn failure_response(failure: FrameFailure) -> Response {
    let status = match failure {
        FrameFailure::NotFound => StatusCode::NOT_FOUND,
        FrameFailure::NotRunning | FrameFailure::NotReady | FrameFailure::Unavailable => {
            StatusCode::SERVICE_UNAVAILABLE
        }
        FrameFailure::Unsupported => StatusCode::NOT_IMPLEMENTED,
    };
    error_response(status, &failure.to_string())
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Scans JPEG markers for a Start-Of-Frame segment without decoding pixels and
/// verifies dimensions stay within safe bounds against decompression bombs.
fn jpeg_dimensions_safe(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return false;
    }
    let mut i = 2;
    while i + 1 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xff {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xff {
            i += 1;
        }
        if i >= bytes.len() {
            return false;
        }
        let marker = bytes[i];
        i += 1;
        // Standalone markers (TEM, RST0..RST7, SOI, EOI) have no length field.
        if marker == 0x01 || (0xd0..=0xd9).contains(&marker) {
            if marker == 0xd9 {
                return false;
            }
            continue;
        }
        if i + 2 > bytes.len() {
            return false;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            return false;
        }
        let is_sof = matches!(
            marker,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
        );
        if is_sof {
            if seg_len < 7 {
                return false;
            }
            let h = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
            let w = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
            return w > 0
                && h > 0
                && w <= MAX_JPEG_DIMENSION
                && h <= MAX_JPEG_DIMENSION
                && u64::from(w) * u64::from(h) <= MAX_JPEG_PIXELS;
        }
        i += seg_len;
    }
    false
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_concurrent_requests_and_caches_decoded_jpeg() {
        let mailbox = Mailbox::default();
        mailbox.seen();
        let req1 = mailbox
            .request("linux-dev".into(), None, 640, 55, None)
            .unwrap();
        let req2 = mailbox
            .request("linux-dev".into(), None, 640, 55, None)
            .unwrap();
        let asks = mailbox.take(Duration::from_millis(10));
        assert_eq!(asks.len(), 1);
        let id = asks[0].id;
        // Valid minimal JPEG with SOF0 declaring 640x400.
        let jpeg_bytes = vec![
            0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x01, 0x90, 0x02, 0x80, 0x01, 0x01, 0x11,
            0x00, 0xff, 0xd9,
        ];
        // Oversized 8000x8000 SOF0 is rejected before serving to phones.
        let bomb = vec![
            0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x1f, 0x40, 0x1f, 0x40, 0x01, 0x01, 0x11,
            0x00, 0xff, 0xd9,
        ];
        assert!(jpeg_dimensions_safe(&jpeg_bytes));
        assert!(!jpeg_dimensions_safe(&bomb));
        mailbox.answer(
            id,
            FrameAnswer::Frame {
                hash: "abc123".into(),
                width: 1280,
                height: 800,
                jpeg: Some(base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes)),
            },
        );
        for req in [req1, req2] {
            let RequestState::Wait(mut rx) = req else {
                panic!("expected wait");
            };
            let resolved = rx.try_recv().unwrap();
            match resolved {
                ResolvedFrame::Image { hash, jpeg, .. } => {
                    assert_eq!(hash, "abc123");
                    assert_eq!(jpeg.as_ref(), jpeg_bytes.as_slice());
                }
                _ => panic!("expected image"),
            }
        }
        mailbox.hold_cache();
        // Subsequent conditional request hits short-TTL cache with 0 captures!
        let cached = mailbox
            .request("linux-dev".into(), None, 640, 55, Some("abc123".into()))
            .unwrap();
        assert!(matches!(
            cached,
            RequestState::Immediate(ResolvedFrame::Unchanged { ref hash, .. }) if hash == "abc123"
        ));
    }
}
