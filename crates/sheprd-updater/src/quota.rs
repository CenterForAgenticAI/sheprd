//! GitHub's allowance for requests made without an account, last reported to
//! an update check. GitHub counts it per public IP address, apart from any
//! signed-in account's, so it can be spent while every account has room.

use chrono::{DateTime, Utc};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnonymousQuota {
    pub limit: u64,
    pub remaining: u64,
    /// When GitHub answers again, or refills the allowance.
    pub reset: DateTime<Utc>,
    /// Whether GitHub refuses requests until `reset`.
    pub blocked: bool,
}

impl AnonymousQuota {
    pub fn used(&self) -> u64 {
        self.limit.saturating_sub(self.remaining)
    }
}

static LATEST: Mutex<Option<AnonymousQuota>> = Mutex::new(None);

/// The last report, until its window ends: the counts mean nothing after.
/// Never blocks, as the UI thread reads it; `Err` while a worker writes.
pub fn anonymous_quota(now: DateTime<Utc>) -> Result<Option<AnonymousQuota>, Contended> {
    let latest = LATEST.try_lock().map_err(|_| Contended)?;
    Ok(latest.filter(|quota| quota.reset > now))
}

/// The report was being written; ask again later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contended;

/// Keeps an API answer's allowance. Asset downloads carry none.
pub(super) fn record(status: u16, headers: &ureq::http::HeaderMap, now: DateTime<Utc>) {
    if let Some(quota) = parse(status, headers, now)
        && let Ok(mut latest) = LATEST.lock()
    {
        *latest = Some(quota);
    }
}

fn parse(
    status: u16,
    headers: &ureq::http::HeaderMap,
    now: DateTime<Utc>,
) -> Option<AnonymousQuota> {
    let number = |name| headers.get(name)?.to_str().ok()?.trim().parse::<u64>().ok();
    let limit = number("x-ratelimit-limit")?;
    let remaining = number("x-ratelimit-remaining").filter(|remaining| *remaining <= limit)?;
    let refused = matches!(status, 403 | 429) && super::quota_exhausted(headers);
    Some(AnonymousQuota {
        limit,
        remaining,
        reset: super::rate_limit_reset(headers, now)?,
        blocked: refused || remaining == 0,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> ureq::http::HeaderMap {
        pairs
            .iter()
            .map(|(name, value)| {
                (
                    ureq::http::HeaderName::from_static(name),
                    value.parse().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn a_spent_allowance_blocks_until_its_reset() {
        let now = DateTime::from_timestamp(2_000_000_000, 0).unwrap();
        let spent = headers(&[
            ("x-ratelimit-limit", "60"),
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "2000000240"),
        ]);
        let quota = parse(403, &spent, now).unwrap();
        assert_eq!((quota.used(), quota.limit, quota.blocked), (60, 60, true));
        assert_eq!((quota.reset - now).num_seconds(), 240);
        assert_eq!(parse(403, &spent, quota.reset), None, "the window ended");
    }

    #[test]
    fn room_left_blocks_only_when_github_asks_to_wait() {
        let now = DateTime::from_timestamp(2_000_000_000, 0).unwrap();
        let mut left = headers(&[
            ("x-ratelimit-limit", "60"),
            ("x-ratelimit-remaining", "12"),
            ("x-ratelimit-reset", "2000000240"),
        ]);
        assert!(!parse(200, &left, now).unwrap().blocked);
        assert!(!parse(403, &left, now).unwrap().blocked);
        left.insert("retry-after", "30".parse().unwrap());
        let quota = parse(429, &left, now).unwrap();
        assert!(quota.blocked);
        assert_eq!((quota.reset - now).num_seconds(), 30);
        assert_eq!(parse(200, &headers(&[]), now), None);
    }
}
