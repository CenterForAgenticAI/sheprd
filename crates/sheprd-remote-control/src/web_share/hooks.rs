//! Webhooks (`docs/webhooks-plan.md`), which come one of two ways.
//!
//! On a relay with a web zone, at the hooks name: a sender that
//! reached `HOOKS.HOST.ZONE` through the relay, its TLS ended here. This
//! side only carries requests: it refuses anything but `POST /h/{token}`
//! within the limits, then hands the delivery to the automation daemon over
//! its socket (`crate::hooks`) and answers with the status it gives. Which
//! hook a token names is the automation daemon's to say.
//!
//! On a relay that takes webhooks at its own name ([`relayed`]): the relay
//! ended the sender's TLS, checked the same limits, and dials with the key
//! this computer named for it ([`Address`]).
//!
//! Nothing is kept, and the log names no token, path, or address.

use super::WebShare;
use crate::hooks::{self, Answer, Delivery};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header,
};
use sha2::{Digest, Sha256};
use sheprd_relay::{Endpoint, RouteId, route::hooks_dial_key, wire::Key};
use std::{
    net::SocketAddr,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// How long a sender has to send its whole request once it started.
const READ: Duration = Duration::from_secs(5);
/// How long the automation daemon has to answer.
const ANSWER: Duration = Duration::from_secs(5);
/// How long one connection may stay open, requests included.
pub(super) const CONNECTION: Duration = Duration::from_secs(30);
/// Deliveries a minute, for every hook of this computer together.
const PER_MINUTE: u32 = 600;

/// Deliveries counted in the current minute.
#[derive(Debug)]
pub(super) struct Window {
    started: Instant,
    count: u32,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            count: 0,
        }
    }
}

impl Window {
    /// Counts one delivery at `now`; whether it is within the limit.
    fn admit(&mut self, now: Instant) -> bool {
        if now.duration_since(self.started) >= Duration::from_secs(60) {
            self.started = now;
            self.count = 0;
        }
        self.count = self.count.saturating_add(1);
        self.count <= PER_MINUTE
    }
}

/// A bare answer: no body, no cookie, nothing to cache.
fn answer(status: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

/// The token of `POST /h/{token}`, or none for any other request line.
fn token_of(request: &Request<Incoming>) -> Option<String> {
    if request.method() != hyper::Method::POST {
        return None;
    }
    let token = request.uri().path().strip_prefix(hooks::PATH_PREFIX)?;
    hooks::valid_token(token).then(|| token.to_owned())
}

/// Whether the body's media type is one a webhook sends.
fn accepted_type(request: &Request<Incoming>) -> bool {
    request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(hooks::accepted_type)
}

/// The headers as the automation daemon gets them, or none past the limits.
fn headers_of(request: &Request<Incoming>) -> Option<Vec<(String, String)>> {
    let headers = request.headers();
    if headers.len() > hooks::MAX_HEADERS {
        return None;
    }
    let mut bytes = 0usize;
    let mut out = Vec::with_capacity(headers.len());
    for (name, value) in headers {
        let value = value.to_str().ok()?;
        bytes = bytes.saturating_add(name.as_str().len() + value.len());
        if bytes > hooks::MAX_HEADER_BYTES {
            return None;
        }
        out.push((name.as_str().to_owned(), value.to_owned()));
    }
    Some(out)
}

/// Answers one request from `sender`.
pub(super) async fn handle(
    web: &WebShare,
    sender: SocketAddr,
    request: Request<Incoming>,
) -> Response<Full<Bytes>> {
    let Some(socket) = web.hooks_socket() else {
        return answer(StatusCode::NOT_FOUND);
    };
    let Some(token) = token_of(&request) else {
        return answer(StatusCode::NOT_FOUND);
    };
    if !admitted(web) {
        return answer(StatusCode::TOO_MANY_REQUESTS);
    }
    let Some(headers) = headers_of(&request) else {
        return answer(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
    };
    if !accepted_type(&request) {
        return answer(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let declared = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if declared.is_some_and(|length| length > hooks::MAX_BODY as u64) {
        return answer(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let query = request.uri().query().map(str::to_owned);
    let body = Limited::new(request.into_body(), hooks::MAX_BODY);
    let body = match tokio::time::timeout(READ, body.collect()).await {
        Ok(Ok(collected)) => collected.to_bytes(),
        Ok(Err(error))
            if error
                .downcast_ref::<http_body_util::LengthLimitError>()
                .is_some() =>
        {
            return answer(StatusCode::PAYLOAD_TOO_LARGE);
        }
        Ok(Err(_)) => return answer(StatusCode::BAD_REQUEST),
        Err(_) => return answer(StatusCode::REQUEST_TIMEOUT),
    };
    let delivery = Delivery {
        token,
        headers,
        query,
        sender: Some(sender.to_string()),
        received_at: now(),
    };
    answer(deliver(socket, &delivery, &body).await)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Counts one delivery; whether this computer takes it now.
fn admitted(web: &WebShare) -> bool {
    web.hooks_window
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .admit(Instant::now())
}

/// Hands `delivery` to the automation daemon at `socket`: the status for its
/// sender.
async fn deliver(socket: &Path, delivery: &Delivery, body: &[u8]) -> StatusCode {
    match tokio::time::timeout(ANSWER, hand_over(socket, delivery, body)).await {
        Ok(Ok(answer_given)) if answer_given.is_allowed() => {
            StatusCode::from_u16(answer_given.status).unwrap_or(StatusCode::BAD_GATEWAY)
        }
        Ok(Ok(_)) => {
            tracing::warn!("the automation daemon gave a webhook a status it may not");
            StatusCode::BAD_GATEWAY
        }
        Ok(Err(error)) => {
            tracing::debug!(%error, "the automation daemon did not take a webhook");
            StatusCode::SERVICE_UNAVAILABLE
        }
        Err(_) => {
            tracing::debug!("the automation daemon did not answer a webhook in time");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

/// This computer's webhooks address on one relay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Address {
    /// The dial key it stands for, which lets the relay through to here.
    pub(crate) key: Key,
    /// What a hook's token completes.
    pub(crate) url: String,
}

/// What a relay's own secret is hashed under.
const RELAY_CONTEXT: &[u8] = b"sheprd/webhooks-relay/v1\0";

impl Address {
    /// The address on `endpoint` of the computer listening on `route`, from
    /// the `secret` it keeps. Each relay gets a secret of its own, so one
    /// cannot reach this computer through another.
    pub(super) fn new(secret: &[u8; 32], endpoint: &Endpoint, route: &RouteId) -> Self {
        let own: [u8; 32] = Sha256::new()
            .chain_update(RELAY_CONTEXT)
            .chain_update(secret)
            .chain_update(endpoint.to_string())
            .finalize()
            .into();
        let mut key: Key = [0; sheprd_relay::wire::KEY_LEN];
        key.copy_from_slice(
            hooks_dial_key(&own)
                .verifying_key()
                .to_sec1_point(true)
                .as_bytes(),
        );
        Self {
            key,
            url: endpoint
                .hooks(route, &URL_SAFE_NO_PAD.encode(own))
                .to_string(),
        }
    }
}

/// Serves one delivery a relay took for this computer over `io`.
pub(crate) async fn relayed(
    web: &WebShare,
    mut io: impl AsyncRead + AsyncWrite + Unpin,
) -> std::io::Result<()> {
    let read = async {
        let mut bytes = Vec::new();
        frame(&mut io, hooks::MAX_META, &mut bytes).await?;
        frame(&mut io, hooks::MAX_BODY, &mut bytes).await?;
        hooks::read_delivery(&mut bytes.as_slice())
    };
    let (mut delivery, body) = tokio::time::timeout(READ, read)
        .await
        .map_err(|_| std::io::ErrorKind::TimedOut)??;
    delivery.received_at = now();
    let status = match web.hooks_socket() {
        None => StatusCode::NOT_FOUND,
        Some(_) if !admitted(web) => StatusCode::TOO_MANY_REQUESTS,
        Some(socket) => deliver(socket, &delivery, &body).await,
    };
    let mut answer = Vec::new();
    hooks::write_answer(
        &mut answer,
        Answer {
            status: status.as_u16(),
        },
    )?;
    io.write_all(&answer).await?;
    io.shutdown().await
}

/// Reads one frame of at most `limit` bytes onto `out`, its length included.
async fn frame(
    io: &mut (impl AsyncRead + Unpin),
    limit: usize,
    out: &mut Vec<u8>,
) -> std::io::Result<()> {
    let length = io.read_u32().await?;
    let size = usize::try_from(length).unwrap_or(usize::MAX);
    if size > limit {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    out.extend_from_slice(&length.to_be_bytes());
    let start = out.len();
    out.resize(start + size, 0);
    io.read_exact(&mut out[start..]).await?;
    Ok(())
}

/// Sends `delivery` and `body` over the automation daemon's socket and
/// reads its answer.
#[cfg(unix)]
async fn hand_over(socket: &Path, delivery: &Delivery, body: &[u8]) -> std::io::Result<Answer> {
    let bytes = hooks::encode_delivery(delivery, body)?;
    let mut stream = tokio::net::UnixStream::connect(socket).await?;
    stream.write_all(&bytes).await?;
    stream.flush().await?;
    let mut length = [0; 4];
    stream.read_exact(&mut length).await?;
    let length = usize::try_from(u32::from_be_bytes(length)).unwrap_or(usize::MAX);
    if length > hooks::MAX_ANSWER {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "answer over its limit",
        ));
    }
    let mut answer = vec![0; length];
    stream.read_exact(&mut answer).await?;
    hooks::decode_answer(&answer)
}

/// Windows has no automation daemon socket yet: webhooks answer 503.
#[cfg(not(unix))]
async fn hand_over(_: &Path, _: &Delivery, _: &[u8]) -> std::io::Result<Answer> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "webhooks need a Unix socket",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_admits_600_a_minute_then_starts_again() {
        let start = Instant::now();
        let mut window = Window {
            started: start,
            count: 0,
        };
        for _ in 0..PER_MINUTE {
            assert!(window.admit(start));
        }
        assert!(!window.admit(start + Duration::from_secs(59)));
        assert!(window.admit(start + Duration::from_secs(60)));
    }
}
