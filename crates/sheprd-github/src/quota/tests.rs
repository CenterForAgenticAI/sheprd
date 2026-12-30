#![allow(clippy::unwrap_used)]
use crate::quota::*;

mod contention;

// Tests that write the process-wide transport cache coordinate explicitly.
static SERIAL: Mutex<()> = Mutex::new(());

fn known(token: &SecretString) -> Option<Quota> {
    let Observation::Ready(quota) = latest(token) else {
        panic!("unexpected contended quota read")
    };
    quota
}

fn headers() -> ureq::http::HeaderMap {
    let mut headers = ureq::http::HeaderMap::new();
    for (name, value) in [
        ("x-ratelimit-limit", "5000"),
        ("x-ratelimit-remaining", "29"),
        ("x-ratelimit-reset", "2000000000"),
    ] {
        headers.insert(name, value.parse().unwrap());
    }
    headers
}

#[test]
fn captures_points_from_headers_and_keeps_credentials_separate() {
    let _serial = SERIAL.lock().unwrap();
    let first = SecretString::from("quota-first");
    let second = SecretString::from("quota-second");
    record(&first, &headers());
    let quota = known(&first).unwrap();
    assert_eq!((quota.used, quota.limit, quota.remaining), (4971, 5000, 29));
    assert_eq!(quota.reset.unwrap().timestamp(), 2000000000);
    assert_eq!(known(&second), None);
    let mut headers = headers();
    headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
    record(&first, &headers);
    assert_eq!(known(&first).unwrap().used, 5000);
}

#[test]
fn absent_or_invalid_quota_is_not_fabricated() {
    assert_eq!(parse(&ureq::http::HeaderMap::new()), None);
    let mut headers = headers();
    headers.insert("x-ratelimit-remaining", "5001".parse().unwrap());
    assert_eq!(parse(&headers), None);
    headers.insert("x-ratelimit-remaining", "invalid".parse().unwrap());
    assert_eq!(parse(&headers), None);
}

#[test]
fn exhausted_quota_waits_only_until_its_reported_reset() {
    let reset = DateTime::from_timestamp(2_000_000_000, 0).unwrap();
    let mut quota = Quota {
        limit: 5000,
        used: 5000,
        remaining: 0,
        reset: Some(reset),
    };
    let now = reset - TimeDelta::minutes(29);
    assert_eq!(
        quota.retry_after(now),
        Some(std::time::Duration::from_secs(1740))
    );
    assert_eq!(quota.retry_after(reset), None);
    assert_eq!(quota.retry_after(reset + TimeDelta::seconds(1)), None);
    quota.remaining = 1;
    assert_eq!(quota.retry_after(now), None);
    quota.remaining = 0;
    quota.reset = None;
    assert_eq!(quota.retry_after(now), None);
}

/// Seen on one account: requests kept answering from a second allowance
/// while GitHub refused others for the first.
#[test]
fn of_two_allowances_the_one_running_out_is_told() {
    let _serial = SERIAL.lock().unwrap();
    let token = SecretString::from("quota-two-counters");
    let mut spent = headers();
    spent.insert("x-ratelimit-remaining", "0".parse().unwrap());
    record(&token, &spent);
    let mut other = headers();
    other.insert("x-ratelimit-remaining", "3178".parse().unwrap());
    other.insert("x-ratelimit-reset", "2000000233".parse().unwrap());
    record(&token, &other);
    assert_eq!(known(&token).unwrap().remaining, 0);
    // Its refill, reported under a later reset, takes its place once due.
    let mut known = Known {
        key: key(&token),
        login: None,
        quotas: Vec::new(),
    };
    let at = |minutes: i64| DateTime::from_timestamp(2_000_000_000 + minutes * 60, 0).unwrap();
    let quota = |remaining, minutes: i64| Quota {
        limit: 5000,
        used: 5000 - remaining,
        remaining,
        reset: Some(at(minutes)),
    };
    known.take(quota(0, 0), at(-20));
    known.take(quota(4999, 60), at(1));
    assert_eq!(known.tightest(at(1)).unwrap().remaining, 4999);
    assert_eq!(known.quotas.len(), 1);
}

#[test]
fn reported_usage_can_exceed_the_allowance() {
    let mut headers = headers();
    headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
    headers.insert("x-ratelimit-used", "5001".parse().unwrap());
    assert_eq!(parse(&headers).unwrap().used, 5001);
}

#[test]
fn an_account_publishes_transport_usage_and_drops_it_when_signed_out() {
    let _serial = SERIAL.lock().unwrap();
    let mut auth = crate::Auth::connected_fixture();
    let token = std::sync::Arc::new(SecretString::from("quota-account-poll"));
    auth.profile.as_mut().unwrap().token = token.clone();
    record(&token, &headers());
    assert!(auth.poll());
    assert_eq!(auth.quota().unwrap().remaining, 29);
    auth.profile = None;
    assert_eq!(auth.quota(), None);
    assert!(auth.poll());
    assert_eq!(auth.quota(), None);
}

/// The counts move with every request and show only on the GitHub page, so
/// while it is closed only gaining or losing the quota is a change.
#[test]
fn hidden_quota_counts_are_not_changes() {
    let _serial = SERIAL.lock().unwrap();
    let mut auth = crate::Auth::connected_fixture();
    let token = std::sync::Arc::new(SecretString::from("quota-hidden-poll"));
    auth.profile.as_mut().unwrap().token = token.clone();
    record(&token, &headers());
    assert!(auth.poll_showing_quota(false), "a quota appears");
    let mut moved = headers();
    moved.insert("x-ratelimit-remaining", "28".parse().unwrap());
    record(&token, &moved);
    assert!(!auth.poll_showing_quota(false));
    assert_eq!(auth.quota().unwrap().remaining, 28);
    moved.insert("x-ratelimit-remaining", "27".parse().unwrap());
    record(&token, &moved);
    assert!(auth.poll_showing_quota(true), "shown on the GitHub page");
}

#[test]
fn an_enterprise_account_is_logged_under_its_server() {
    let _serial = SERIAL.lock().unwrap();
    let logged = |server: crate::Server, token: &str| {
        let token = crate::ServerToken::new(server, std::sync::Arc::new(token.into()));
        let mut answer = Ok(serde_json::json!({"data": {
            "sheprdBudget": {"cost": 1}, "sheprdAccount": {"login": "Mona"}
        }}));
        log_call("test", &token, None, &mut answer);
        update(&token.token, |known| known.login.clone()).flatten()
    };
    let server = crate::Server::of_host("git.example.com").unwrap();
    assert_eq!(
        logged(server, "quota-enterprise").as_deref(),
        Some("mona@git.example.com")
    );
    assert_eq!(
        logged(crate::Server::GitHub, "quota-github").as_deref(),
        Some("mona")
    );
}

#[test]
fn rest_calls_distinguish_rate_limits_from_permission_and_merge_errors() {
    let mut headers = headers();
    assert_eq!(rest_call(200, &headers).resource, "core");
    assert!(!rest_call(403, &headers).refused);
    assert!(!rest_call(409, &headers).refused);
    assert!(rest_call(429, &headers).refused);
    headers.insert("x-ratelimit-resource", "search".parse().unwrap());
    headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
    let call = rest_call(403, &headers);
    assert!(call.refused);
    assert_eq!(call.resource, "search");
    assert_eq!(call.left.unwrap().remaining, 0);
    assert!(!rest_call(200, &headers).refused);
}
