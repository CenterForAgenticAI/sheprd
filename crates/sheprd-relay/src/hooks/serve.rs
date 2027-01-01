//! The webhooks route, on a relay that turned it on.
//!
//! What one computer's webhooks may take is held per route ([`Lanes`]), and
//! refusals never count against the sender: GitHub sends for everyone from
//! the same few addresses, so a ban earned by one would stop them all.

use super::{Answer, Delivery, MAX_ANSWER, MAX_BODY, MAX_HEADER_BYTES, MAX_HEADERS};
use crate::{
    RouteId, broker,
    bucket::{Limiter, Outcome, Rate},
    guard::Guard,
    hub::{Accepted, Hub, PerAddress, Room, Session},
    metrics::{RateLimited, WebhookEnd},
    route::hooks_dial_key,
    splice::{Peer, splice_until},
    web::Shared,
    wire::{Key, Status},
};
use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::StreamExt as _;
use sha2::{Digest as _, Sha256};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream},
    sync::{OwnedSemaphorePermit, Semaphore, oneshot},
};

/// How long a delivery may take in all. GitHub gives up after 10 seconds.
const DEADLINE: Duration = Duration::from_secs(9);
/// How long a delivery keeps asking for a session while the relay has no
/// room for one: its computer's address shares its sessions and buffers with
/// every other session from there, and has them back in moments.
const ROOM: Duration = Duration::from_secs(6);
/// The first and the longest wait between two such tries.
const TRY_AGAIN: [Duration; 2] = [Duration::from_millis(50), Duration::from_millis(500)];
/// How long a sender has to send its body.
const READ: Duration = Duration::from_secs(5);
/// The largest body read only to refuse it, GitHub's own limit.
const REFUSED: usize = 25 * 1024 * 1024;
/// Deliveries a minute for one computer, as many as it takes itself.
const PER_MINUTE: u32 = 600;
/// Addresses not seen to work that one sender may try a minute, a quarter of
/// it at once: each costs the relay a key derivation. Ones that worked cost
/// none and are never held back by it, since GitHub's few addresses send for
/// strangers too.
const STRANGERS_PER_MINUTE: u32 = 600;
/// Deliveries handed to one computer at once; the others wait their turn.
const AT_ONCE: usize = 4;
/// What deliveries may take at once, in KiB: for one computer, and in all.
const LANE_KIB: usize = 2 * 1024;
const TOTAL_KIB: usize = 64 * 1024;
/// What the smallest delivery counts for, so waiting ones stay few too: 128
/// for one computer, as one push of a large CI sends some 40 a second.
const LEAST_KIB: usize = 16;
/// How long a route's lane is kept after its last delivery: longer than its
/// rate takes to refill.
const KEPT: Duration = Duration::from_secs(60);
/// Bytes buffered between the session and the handler.
const PIPE: usize = 64 * 1024;

/// The least time between two log lines about webhooks in trouble.
const LOG_EVERY: Duration = Duration::from_secs(10);

/// Holds log lines to one per [`LOG_EVERY`], counting those left out: a burst
/// refuses hundreds for one reason.
#[derive(Debug, Default)]
struct Quiet(Mutex<(Option<Instant>, u64)>);

impl Quiet {
    /// How many lines were left out since the last one, when it is time for
    /// another at `now`.
    fn speak(&self, now: Instant) -> Option<u64> {
        let mut held = lock(&self.0);
        if held
            .0
            .is_some_and(|last| now.saturating_duration_since(last) < LOG_EVERY)
        {
            held.1 = held.1.saturating_add(1);
            return None;
        }
        held.0 = Some(now);
        Some(std::mem::take(&mut held.1))
    }
}

/// Why a webhook got no answer from its computer: the status for its sender,
/// and what the metrics call it.
#[derive(Clone, Copy, Debug)]
struct Refusal(StatusCode, WebhookEnd);

/// The relay's own refusals of a request, told by their status alone.
impl From<StatusCode> for Refusal {
    fn from(status: StatusCode) -> Self {
        let end = match status {
            StatusCode::TOO_MANY_REQUESTS => WebhookEnd::RateLimited,
            StatusCode::REQUEST_TIMEOUT => WebhookEnd::Timeout,
            _ => WebhookEnd::Malformed,
        };
        Self(status, end)
    }
}

/// What one computer's webhooks have under way.
#[derive(Debug)]
struct Lane {
    at_once: Arc<Semaphore>,
    kib: Arc<Semaphore>,
    rate: Mutex<Limiter<()>>,
}

/// Every computer's lane, and what they share.
#[derive(Debug)]
pub(crate) struct Lanes {
    at_once: usize,
    kib: Arc<Semaphore>,
    /// The last address that worked on each route: its secret's SHA-256 and
    /// the dial key it stands for.
    known: Mutex<HashMap<RouteId, ([u8; 32], Key)>>,
    lanes: Mutex<HashMap<RouteId, (Arc<Lane>, Instant)>>,
    origin: Instant,
    /// What each computer's address was sent this hour. Apart from the hub's
    /// own guard, and never asked for a ban: a computer sent too much is only
    /// sent no more, on whichever route.
    received: Guard,
    /// Tries at addresses not in `known`, per sender.
    strangers: PerAddress,
    /// Apart, so that waits do not keep a loss out of the log.
    lost: Quiet,
    waits: Quiet,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lanes {
    /// Lanes that never want more sessions than `per_key`, what the relay
    /// allows one dial key, and that let `received` count what each address
    /// is sent.
    pub(crate) fn new(per_key: usize, received: Guard) -> Self {
        let origin = Instant::now();
        Self {
            at_once: AT_ONCE.min(per_key),
            kib: Arc::new(Semaphore::new(TOTAL_KIB)),
            known: Mutex::default(),
            lanes: Mutex::default(),
            origin,
            received,
            strangers: PerAddress::new(STRANGERS_PER_MINUTE, origin),
            lost: Quiet::default(),
            waits: Quiet::default(),
        }
    }

    /// The dial key of the address with `secret`, by its SHA-256, if it last
    /// worked on `route`.
    fn known(&self, route: RouteId, secret: &[u8; 32]) -> Option<Key> {
        lock(&self.known)
            .get(&route)
            .filter(|(known, _)| known == secret)
            .map(|(_, key)| *key)
    }

    /// Notes that the address with `secret` stands for `key`, which `route`'s
    /// listener names, and forgets those `named` says no listener does.
    fn learn(
        &self,
        route: RouteId,
        secret: [u8; 32],
        key: Key,
        named: impl Fn(RouteId, &Key) -> bool,
    ) {
        let mut known = lock(&self.known);
        if known.get(&route) == Some(&(secret, key)) {
            return;
        }
        known.retain(|route, (_, key)| named(*route, key));
        known.insert(route, (secret, key));
    }

    /// `route`'s lane, spending one of its deliveries, or `None` when it has
    /// none left. Only for a route whose listener named the key: strangers
    /// must not make lanes.
    fn enter(&self, route: RouteId) -> Option<Arc<Lane>> {
        let now = Instant::now();
        let mut lanes = lock(&self.lanes);
        lanes.retain(|_, (lane, used)| {
            Arc::strong_count(lane) > 1 || now.saturating_duration_since(*used) < KEPT
        });
        let (lane, used) = lanes.entry(route).or_insert_with(|| {
            let lane = Lane {
                at_once: Arc::new(Semaphore::new(self.at_once)),
                kib: Arc::new(Semaphore::new(LANE_KIB)),
                rate: Mutex::new(Limiter::bounded(Rate::per_minute(PER_MINUTE), 1)),
            };
            (Arc::new(lane), now)
        });
        *used = now;
        let lane = Arc::clone(lane);
        drop(lanes);
        let now_ms = u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX);
        let allowed = lock(&lane.rate).allow((), now_ms);
        allowed.then_some(lane)
    }

    /// Room for a delivery that holds `length` bytes, in `lane` and in all.
    fn room(&self, lane: &Lane, length: usize) -> Option<[OwnedSemaphorePermit; 2]> {
        let kib = u32::try_from(length.div_ceil(1024).max(LEAST_KIB)).ok()?;
        let own = Arc::clone(&lane.kib).try_acquire_many_owned(kib).ok()?;
        let all = Arc::clone(&self.kib).try_acquire_many_owned(kib).ok()?;
        Some([own, all])
    }
}

/// The webhooks route, for a relay that knows its public name.
pub(crate) fn routes() -> Router<Shared> {
    Router::new().route("/hooks/{route}/{secret}/h/{token}", post(receive))
}

/// A bare answer: no body, nothing to cache.
fn answer(status: StatusCode) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

async fn receive(
    State(shared): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path((route, secret, token)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let sender = shared.address(peer, request.headers()).to_canonical();
    let taken = take(
        &shared,
        SocketAddr::new(sender, 0),
        (&route, &secret, token),
        request,
    );
    // Whatever is under way ends with the future: a stalled computer holds
    // its own places, not the sender.
    let (status, end) = match tokio::time::timeout(DEADLINE, taken).await {
        Ok(Ok(status)) if status.is_success() => (status, WebhookEnd::Accepted),
        Ok(Ok(status)) => (status, WebhookEnd::Refused),
        Ok(Err(Refusal(status, end))) => (status, end),
        Err(_) => (StatusCode::GATEWAY_TIMEOUT, WebhookEnd::Timeout),
    };
    let hub = &shared.hub;
    hub.metrics.webhooks.ended(end);
    // Not those for nobody: anyone can send them.
    if matches!(
        end,
        WebhookEnd::BadAnswer | WebhookEnd::Busy | WebhookEnd::QueueFull | WebhookEnd::Timeout
    ) && let Some(left_out) = hub.deliveries.lost.speak(Instant::now())
    {
        tracing::warn!(
            outcome = end.label(),
            status = status.as_u16(),
            left_out,
            "a webhook did not reach its computer"
        );
    }
    answer(status)
}

/// Hands one request to the computer it names; the status for the sender,
/// as an error when the relay itself decided it.
///
/// An address no listening computer named answers 503, whether the computer
/// is off or never existed: the sender may try again, and Sheprd asks GitHub
/// for the deliveries that got it once the computer is back.
async fn take(
    shared: &Shared,
    sender: SocketAddr,
    (route, secret, token): (&str, &str, String),
    request: Request,
) -> Result<StatusCode, Refusal> {
    let arrived = tokio::time::Instant::now();
    let hub = &shared.hub;
    let route = RouteId::parse(route).ok_or(StatusCode::NOT_FOUND)?;
    let mut decoded = [0; 32];
    if URL_SAFE_NO_PAD.decode_slice(secret, &mut decoded).ok() != Some(decoded.len())
        || !super::valid_token(&token)
    {
        return Err(StatusCode::NOT_FOUND.into());
    }
    let secret: [u8; 32] = Sha256::digest(decoded).into();
    let key = match hub.deliveries.known(route, &secret) {
        Some(key) => key,
        None if hub.deliveries.strangers.check(sender.ip()) != Outcome::Allowed => {
            hub.metrics.signals.rate_limited(RateLimited::Webhook);
            return Err(StatusCode::TOO_MANY_REQUESTS.into());
        }
        None => derived(&decoded),
    };
    let computer = hub.naming(route, &key).ok_or(Refusal(
        StatusCode::SERVICE_UNAVAILABLE,
        WebhookEnd::Offline,
    ))?;
    hub.deliveries.learn(route, secret, key, |route, key| {
        hub.names_dial_key(route, key)
    });
    let Some(lane) = hub.deliveries.enter(route) else {
        hub.metrics.signals.rate_limited(RateLimited::Webhook);
        return Err(StatusCode::TOO_MANY_REQUESTS.into());
    };
    let received = &hub.deliveries.received;
    if received.over_budget(computer, Instant::now()) {
        hub.metrics.signals.rate_limited(RateLimited::Webhook);
        return Err(StatusCode::TOO_MANY_REQUESTS.into());
    }
    if !accepted_type(request.headers()) {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE.into());
    }
    let form = is_form(request.headers());
    let headers =
        headers_of(request.headers()).ok_or(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE)?;
    // Told ahead, so its room is held before any of it is read.
    let length = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse::<usize>().ok())
        .ok_or(StatusCode::LENGTH_REQUIRED)?;
    if length > MAX_BODY {
        if length <= REFUSED {
            discard(request.into_body()).await;
        }
        return Err(StatusCode::PAYLOAD_TOO_LARGE.into());
    }
    let delivery = Delivery {
        token,
        headers,
        query: request.uri().query().map(str::to_owned),
        sender: Some(sender.to_string()),
        received_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs()),
    };
    let _room = hub
        .deliveries
        .room(&lane, weight(&delivery, length))
        .ok_or(Refusal(
            StatusCode::SERVICE_UNAVAILABLE,
            WebhookEnd::QueueFull,
        ))?;
    let body = tokio::time::timeout(READ, axum::body::to_bytes(request.into_body(), length))
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    // Only an outsized query is left to refuse.
    let bytes = super::encode_delivery(&delivery, &body).map_err(|_| StatusCode::URI_TOO_LONG)?;
    let repo_hash = hub.metrics.webhooks.hash_repository(&body, form);
    // Only the encoded copy waits for a turn.
    drop((body, delivery));
    let turn = Arc::clone(&lane.at_once)
        .acquire_owned()
        .await
        .map_err(|_| Refusal(StatusCode::SERVICE_UNAVAILABLE, WebhookEnd::QueueFull))?;
    let (accepted, session) = dialed(hub, (route, computer), &key, arrived)
        .await
        .map_err(|status| match status {
            Status::Timeout => Refusal(StatusCode::GATEWAY_TIMEOUT, WebhookEnd::Timeout),
            Status::Busy => Refusal(StatusCode::SERVICE_UNAVAILABLE, WebhookEnd::Busy),
            _ => Refusal(StatusCode::SERVICE_UNAVAILABLE, WebhookEnd::Offline),
        })?;
    received.charge(computer, bytes.len() as u64, Instant::now());
    let (ours, theirs) = tokio::io::duplex(PIPE);
    // The turn is over once the session is: the next one needs its place.
    let held = (turn, accepted.permit);
    let windows = [None, accepted.window];
    // Dropped with this future, answered or out of time, which ends the
    // session: a computer that stopped reading must not keep its turns.
    let (_under_way, done) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _held = held;
        let done = async {
            let _ = done.await;
        };
        splice_until(Peer::Pipe(theirs), accepted.peer, session, windows, done).await;
    });
    let bad = Refusal(StatusCode::BAD_GATEWAY, WebhookEnd::BadAnswer);
    let given = exchange(ours, &bytes).await.map_err(|_| bad)?;
    if !given.is_allowed() {
        return Err(bad);
    }
    let status = StatusCode::from_u16(given.status).map_err(|_| bad)?;
    if status.is_success() {
        hub.metrics.webhook_forwarded(&route, repo_hash);
    }
    Ok(status)
}

/// Dials `route`, whose computer listens from `computer`, for a delivery that
/// came at `arrived`: again while the relay is only out of room, for [`ROOM`].
/// Whoever waits here holds one of its computer's few turns, so no burst makes
/// more than [`AT_ONCE`] of them try.
async fn dialed(
    hub: &Arc<Hub>,
    (route, computer): (RouteId, IpAddr),
    key: &Key,
    arrived: tokio::time::Instant,
) -> Result<(Accepted, Session), Status> {
    let [mut wait, longest] = TRY_AGAIN;
    let mut full: Option<Room> = None;
    let result = loop {
        match broker::deliver(hub, route, key).await {
            Err(Status::Busy) => {
                // As it was when it was first refused, which says the cause.
                if full.is_none() {
                    full = Some(hub.room(&route, key, computer));
                    // Now, as the deadline may drop this before it ends.
                    hub.metrics.webhooks.waited();
                }
                if arrived.elapsed() + wait >= ROOM {
                    break Err(Status::Busy);
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(longest);
            }
            other => break other,
        }
    };
    if let Some(full) = full
        && let Some(left_out) = hub.deliveries.waits.speak(Instant::now())
    {
        let limits = &hub.limits;
        tracing::warn!(
            delivered = result.is_ok(),
            waited_ms = u64::try_from(arrived.elapsed().as_millis()).unwrap_or(u64::MAX),
            address_sessions = full.address_sessions,
            max_sessions_per_ip = limits.max_sessions_per_ip,
            route_sessions = full.route_sessions,
            max_sessions_per_route = limits.max_sessions_per_route,
            key_sessions = full.key_sessions,
            sessions = full.sessions,
            max_sessions = limits.max_sessions,
            address_buffer = full.address_buffer,
            max_buffer_per_ip = limits.buffer_per_ip(),
            buffer = full.buffer,
            max_buffer = limits.max_buffer,
            left_out,
            "a webhook found the relay without room for its computer"
        );
    }
    result
}

/// The bytes `delivery` holds while it waits, with a body of `length`: its
/// headers and query may outweigh a small one.
fn weight(delivery: &Delivery, length: usize) -> usize {
    let headers = delivery
        .headers
        .iter()
        .map(|(name, value)| name.len() + value.len())
        .sum::<usize>();
    length + headers + delivery.query.as_ref().map_or(0, String::len)
}

/// The dial key the address holding `secret` stands for.
fn derived(secret: &[u8; 32]) -> Key {
    let mut key = [0; crate::wire::KEY_LEN];
    key.copy_from_slice(
        hooks_dial_key(secret)
            .verifying_key()
            .to_sec1_point(true)
            .as_bytes(),
    );
    key
}

/// Reads `body` to nowhere, for as long as a sender may take. Refused before
/// it is sent, a proxy in front answers 502 in place of the relay's status,
/// and Sheprd would ask GitHub for the delivery again.
async fn discard(body: Body) {
    let mut body = body.into_data_stream();
    let read = async { while let Some(Ok(_)) = body.next().await {} };
    let _ = tokio::time::timeout(READ, read).await;
}

/// Writes the delivery `bytes` to the computer and reads its answer.
async fn exchange(mut pipe: DuplexStream, bytes: &[u8]) -> std::io::Result<Answer> {
    pipe.write_all(bytes).await?;
    pipe.flush().await?;
    let length = usize::try_from(pipe.read_u32().await?).unwrap_or(usize::MAX);
    if length > MAX_ANSWER {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut answer = vec![0; length];
    pipe.read_exact(&mut answer).await?;
    super::decode_answer(&answer)
}

/// Whether the body's media type is one a webhook sends.
fn accepted_type(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(super::accepted_type)
}

/// Whether the body uses GitHub's form encoding (`payload=...`).
fn is_form(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| {
            kind.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .eq_ignore_ascii_case("application/x-www-form-urlencoded")
        })
}

/// The sender's headers, or `None` past the limits: without those that
/// belong to one connection, a proxy in front, or a browser.
fn headers_of(headers: &HeaderMap) -> Option<Vec<(String, String)>> {
    const DROPPED: [&str; 11] = [
        "connection",
        "cookie",
        "forwarded",
        "keep-alive",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "via",
        "x-real-ip",
    ];
    let mut bytes = 0usize;
    let mut out = Vec::with_capacity(headers.len());
    for (name, value) in headers {
        let name = name.as_str();
        if DROPPED.contains(&name) || name.starts_with("x-forwarded-") {
            continue;
        }
        let value = value.to_str().ok()?;
        bytes = bytes.saturating_add(name.len() + value.len());
        if bytes > MAX_HEADER_BYTES || out.len() >= MAX_HEADERS {
            return None;
        }
        out.push((name.to_owned(), value.to_owned()));
    }
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
