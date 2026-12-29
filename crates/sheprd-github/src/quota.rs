//! Last reported GraphQL allowance, captured from existing requests rather
//! than spending more requests to measure usage. No credentials are retained.

use chrono::{DateTime, TimeDelta, Utc};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sheprd_client::github_calls::{self, Call, Left};
use std::{collections::VecDeque, sync::Mutex};

/// GitHub's account-wide GraphQL points, not a count of this app's requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Quota {
    pub limit: u64,
    pub remaining: u64,
    pub used: u64,
    pub reset: Option<DateTime<Utc>>,
}

impl Quota {
    /// A depleted primary quota is paused even if the last request succeeded.
    pub fn retry_after(&self, now: DateTime<Utc>) -> Option<std::time::Duration> {
        if self.remaining != 0 {
            return None;
        }
        (self.reset? - now)
            .to_std()
            .ok()
            .filter(|wait| !wait.is_zero())
    }
}

const CAPACITY: usize = 128;
/// Two reports whose resets are this close are of the same allowance.
const SAME_RESET: TimeDelta = TimeDelta::seconds(90);

/// What GitHub told of one credential.
struct Known {
    key: [u8; 32],
    /// Whose it is, once a query's answer said so, as
    /// [`crate::Server::account_name`] names it.
    login: Option<String>,
    /// Its allowances, the last reported last. GitHub was seen to keep two
    /// for one account, each with its own reset, and to refuse while either
    /// is spent.
    quotas: Vec<Quota>,
}

impl Known {
    fn take(&mut self, quota: Quota, now: DateTime<Utc>) {
        self.quotas
            .retain(|known| match (known.reset, quota.reset) {
                (Some(known), Some(reset)) => known > now && (known - reset).abs() > SAME_RESET,
                _ => false,
            });
        self.quotas.push(quota);
    }

    /// The allowance that runs out first, or the last one heard of.
    fn tightest(&self, now: DateTime<Utc>) -> Option<Quota> {
        self.quotas
            .iter()
            .filter(|quota| quota.reset.is_some_and(|reset| reset > now))
            .min_by_key(|quota| quota.remaining)
            .or(self.quotas.last())
            .copied()
    }
}

static QUOTAS: Mutex<VecDeque<Known>> = Mutex::new(VecDeque::new());

fn key(token: &SecretString) -> [u8; 32] {
    Sha256::digest(token.expose_secret().as_bytes()).into()
}

/// Changes what is known of `token`, dropping the credential least recently
/// heard of when there are too many.
fn update<T>(token: &SecretString, change: impl FnOnce(&mut Known) -> T) -> Option<T> {
    let key = key(token);
    let mut all = QUOTAS.lock().ok()?;
    let known = all.iter().position(|known| known.key == key);
    let mut known = match known.and_then(|index| all.remove(index)) {
        Some(known) => known,
        None => Known {
            key,
            login: None,
            quotas: Vec::new(),
        },
    };
    let changed = change(&mut known);
    if all.len() == CAPACITY {
        all.pop_front();
    }
    all.push_back(known);
    Some(changed)
}

/// An unavailable read must not erase an account's last observation.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Observation {
    // keep-sorted start
    Ready(Option<Quota>),
    Unavailable,
    // keep-sorted end
}

/// Nonblocking read used by the account's UI-thread poll.
pub(crate) fn latest(token: &SecretString) -> Observation {
    let key = key(token);
    let Ok(quotas) = QUOTAS.try_lock() else {
        return Observation::Unavailable;
    };
    Observation::Ready(
        quotas
            .iter()
            .find(|known| known.key == key)
            .and_then(|known| known.tightest(Utc::now())),
    )
}

pub(crate) fn record(token: &SecretString, headers: &ureq::http::HeaderMap) {
    if let Some(quota) = parse(headers) {
        update(token, |known| known.take(quota, Utc::now()));
    }
}

/// Adds a GraphQL call to the log this computer's programs share, taking
/// what the answer says of its cost out of `result`.
pub(crate) fn log_call(
    context: &str,
    token: &crate::ServerToken,
    left: Option<Quota>,
    result: &mut crate::Result<Value>,
) {
    let refused = match result {
        Ok(answer) => answer["errors"].as_array().is_some_and(|errors| {
            errors
                .iter()
                .any(|error| matches!(error["type"].as_str(), Some("RATE_LIMIT" | "RATE_LIMITED")))
        }),
        Err(error) => matches!(error, crate::Error::RateLimit { .. }),
    };
    let call = result
        .as_mut()
        .ok()
        .and_then(github_calls::metering)
        .unwrap_or_default();
    let login = update(&token.token, |known| {
        if let Some(login) = &call.account {
            known.login = Some(token.server.account_name(login));
        }
        known.login.clone()
    });
    github_calls::record(Call {
        at_ms: github_calls::now_ms(),
        source: context.to_owned(),
        account: login.flatten(),
        resource: github_calls::GRAPHQL.to_owned(),
        left: left.and_then(shared).or(call.left),
        refused,
        ..call
    });
}

/// Count every REST response, including redirects and rejected writes.
pub(crate) fn log_rest(
    context: &str,
    token: &crate::ServerToken,
    status: u16,
    headers: &ureq::http::HeaderMap,
) {
    let account = update(&token.token, |known| known.login.clone()).flatten();
    github_calls::record(Call {
        source: context.to_owned(),
        account,
        ..rest_call(status, headers)
    });
}

fn rest_call(status: u16, headers: &ureq::http::HeaderMap) -> Call {
    let resource = crate::log::header(headers, "x-ratelimit-resource");
    Call {
        at_ms: github_calls::now_ms(),
        resource: if resource.is_empty() {
            "core"
        } else {
            resource
        }
        .to_owned(),
        refused: status == 429 || (status == 403 && sheprd_updater::quota_exhausted(headers)),
        left: parse(headers).and_then(shared),
        ..Call::default()
    }
}

/// As the shared log keeps an allowance.
fn shared(quota: Quota) -> Option<Left> {
    Some(Left {
        limit: quota.limit,
        remaining: quota.remaining,
        used: quota.used,
        reset_ms: u64::try_from(quota.reset?.timestamp_millis()).ok()?,
    })
}

/// The allowance of the account `login` names
/// ([`crate::Server::account_name`]) that runs out first, as any program on this
/// computer last heard of it.
pub fn tightest(login: &str) -> Option<Quota> {
    let left = github_calls::tightest(login)?;
    Some(Quota {
        limit: left.limit,
        remaining: left.remaining,
        used: left.used,
        reset: DateTime::from_timestamp_millis(i64::try_from(left.reset_ms).ok()?),
    })
}

pub(crate) fn parse(headers: &ureq::http::HeaderMap) -> Option<Quota> {
    let number = |name| headers.get(name)?.to_str().ok()?.parse::<u64>().ok();
    let limit = number("x-ratelimit-limit")?;
    let remaining = number("x-ratelimit-remaining")?;
    let used = number("x-ratelimit-used").unwrap_or(limit.checked_sub(remaining)?);
    if remaining > limit {
        return None;
    }
    Some(Quota {
        limit,
        remaining,
        used,
        reset: number("x-ratelimit-reset")
            .and_then(|at| i64::try_from(at).ok())
            .and_then(|at| DateTime::from_timestamp(at, 0)),
    })
}

#[cfg(test)]
mod tests;
