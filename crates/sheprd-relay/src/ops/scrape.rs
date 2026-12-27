//! Who may read `/metrics`: whoever holds the relay's metrics token, or
//! anyone where the operator said so.
//!
//! The token is read from `Authorization: Bearer` alone, never the URL,
//! which proxies and browsers log. The right token is always let through:
//! wrong ones are rate limited per address, but a guesser sharing the
//! collector's address, or a proxy in front of both, cannot stop its
//! scrapes. What keeps the token from being guessed is its length.

use super::{
    limit::{Limiter, Rate, source_key},
    secret::Secret,
};
use axum::{
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::{
    net::IpAddr,
    sync::{Mutex, PoisonError, RwLock},
    time::Instant,
};

/// Wrong tokens one address may send before it hears 429 instead of 401.
const FAILURES: Rate = Rate {
    burst: 10,
    per_minute: 10,
};
/// Addresses tracked at once, which bounds memory. Past it, newcomers with
/// a wrong token hear 429.
const MAX_ADDRESSES: usize = 4_096;

/// What a scrape must show.
#[derive(Debug)]
enum Policy {
    /// Nothing, by the operator's choice.
    Open,
    /// No token is configured where one is needed: every scrape is refused.
    Closed,
    Token(Secret),
}

/// Checks scrapes. Its token can be replaced while the relay runs.
#[derive(Debug)]
pub struct Scrapes {
    failures: Mutex<Limiter<IpAddr>>,
    policy: RwLock<Policy>,
    started: Instant,
}

/// Why a scrape was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// Too many wrong tokens from this address lately.
    Limited,
    /// No token, or not the right one.
    Unauthorized,
}

impl Scrapes {
    fn new(policy: Policy) -> Self {
        Self {
            failures: Mutex::new(Limiter::bounded(FAILURES, MAX_ADDRESSES)),
            policy: RwLock::new(policy),
            started: Instant::now(),
        }
    }

    /// Lets anyone in.
    #[must_use]
    pub fn open() -> Self {
        Self::new(Policy::Open)
    }

    /// Refuses everyone, until a token is set.
    #[must_use]
    pub fn closed() -> Self {
        Self::new(Policy::Closed)
    }

    /// Lets in whoever holds `token`.
    #[must_use]
    pub fn guarded(token: Secret) -> Self {
        Self::new(Policy::Token(token))
    }

    /// Makes `token` the only one accepted, from the next scrape.
    pub fn replace(&self, token: Secret) {
        *self.policy.write().unwrap_or_else(PoisonError::into_inner) = Policy::Token(token);
    }

    /// Whether a scrape from `caller` with `headers` may go ahead.
    pub fn check(&self, caller: IpAddr, headers: &HeaderMap) -> Result<(), Refusal> {
        let given = bearer(headers);
        let accepted = match &*self.policy.read().unwrap_or_else(PoisonError::into_inner) {
            Policy::Open => true,
            Policy::Closed => false,
            Policy::Token(token) => given.is_some_and(|given| token.matches(given)),
        };
        if accepted {
            return Ok(());
        }
        let since = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut failures = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if failures.allow(source_key(caller), since) {
            Err(Refusal::Unauthorized)
        } else {
            Err(Refusal::Limited)
        }
    }
}

/// The token of an `Authorization: Bearer` header.
fn bearer(headers: &HeaderMap) -> Option<&[u8]> {
    let value = headers.get(header::AUTHORIZATION)?.as_bytes();
    let (scheme, token) = value.split_at_checked(7)?;
    (scheme.eq_ignore_ascii_case(b"bearer ") && !token.is_empty()).then_some(token)
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let mut response = match self {
            Self::Limited => {
                let mut response = StatusCode::TOO_MANY_REQUESTS.into_response();
                response
                    .headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
                response
            }
            Self::Unauthorized => {
                let mut response = StatusCode::UNAUTHORIZED.into_response();
                response
                    .headers_mut()
                    .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
                response
            }
        };
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

/// `text`, a Prometheus exposition, as a response no cache keeps.
#[must_use]
pub fn exposition(text: String) -> Response {
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_TYPE, super::metrics::CONTENT_TYPE),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        text,
    )
        .into_response()
}
