//! `/metrics` over HTTP: behind its own token, and open only on the
//! loopback port made for it.

use super::*;
use crate::web::{Source, router};
use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt as _;
use sheprd_relay::ops::{Scrapes, Secret, auth::Account};
use std::net::SocketAddr;
use tower::ServiceExt as _;

const DASHBOARD: &str = "0123456789abcdef0123456789abcdef";
const SCRAPER: &str = "fedcba9876543210fedcba9876543210";

fn guarded(token: &str) -> Scrapes {
    Scrapes::guarded(Secret::new(token.as_bytes()).unwrap())
}

/// A relay with both tokens.
fn app() -> Router {
    let operator = Operator {
        dashboard: Some(Account::new(DASHBOARD).unwrap()),
        scrapes: Some(Arc::new(guarded(SCRAPER))),
    };
    router(fixture().relay, Source::Proxy, operator)
}

/// What `path` answers a caller at `from`, as Caddy forwards it.
async fn get(app: &Router, path: &str, from: &str, bearer: Option<&str>) -> (StatusCode, String) {
    let mut request = Request::get(path).header("x-forwarded-for", from);
    if let Some(bearer) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
    }
    let mut request = request.body(Body::empty()).unwrap();
    let peer: SocketAddr = "10.0.0.2:4000".parse().unwrap();
    request.extensions_mut().insert(ConnectInfo(peer));
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn only_the_metrics_token_opens_the_metrics() {
    let app = app();
    let home = "203.0.113.9";
    // The dashboard's token is another credential.
    for bearer in [None, Some(""), Some("not the token"), Some(DASHBOARD)] {
        let (status, body) = get(&app, "/metrics", home, bearer).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{bearer:?}");
        assert!(!body.contains("sheprd_push_relay"));
    }
    let query = format!("/metrics?token={SCRAPER}");
    let (status, _) = get(&app, &query, home, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, text) = get(&app, "/metrics", home, Some(SCRAPER)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("sheprd_push_relay_pushes_total{outcome=\"delivered\"} 0"));
    assert!(text.contains("\nsheprd_push_relay_scrapes_refused_total 5\n"));
    for secret in [SCRAPER, DASHBOARD] {
        assert!(!text.contains(secret));
    }
}

#[tokio::test]
async fn a_guesser_is_limited_and_does_not_stop_the_collector() {
    let app = app();
    let shared = "198.51.100.4";
    let mut last = StatusCode::OK;
    for _ in 0..30 {
        (last, _) = get(&app, "/metrics", shared, Some("a guess")).await;
        let (status, _) = get(&app, "/metrics", shared, Some(SCRAPER)).await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    // Keyed by the address Caddy reports, not the proxy's own.
    let (status, _) = get(&app, "/metrics", "203.0.113.9", Some("a guess")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_loopback_port_needs_no_token_and_serves_nothing_else() {
    let relay = fixture().relay;
    let metrics = Arc::clone(relay.metrics());
    let app = crate::dashboard::metrics(metrics, Arc::new(Scrapes::open()), Source::Peer);
    let (status, text) = get(&app, "/metrics", "203.0.113.9", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("sheprd_push_relay_build_info{version="));
    let (status, _) = get(&app, "/dashboard", "203.0.113.9", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[cfg(unix)]
#[test]
fn the_token_file_is_optional_private_long_and_read_again() {
    use crate::{
        Error,
        serve::{read_metrics_token, reload_token},
    };
    use axum::http::HeaderMap;
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metrics-token");
    let write = |text: &str, mode| {
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    assert!(read_metrics_token(&path).unwrap().is_none());
    write("short", 0o600);
    assert!(matches!(
        read_metrics_token(&path),
        Err(Error::Dashboard(
            sheprd_relay::ops::Error::WeakSecret { .. }
        ))
    ));
    write(SCRAPER, 0o644);
    assert!(matches!(
        read_metrics_token(&path),
        Err(Error::NotPrivate { .. })
    ));

    let scrapes = guarded(DASHBOARD);
    let accepts = |token: &str| {
        let mut headers = HeaderMap::new();
        let value = format!("Bearer {token}").parse().unwrap();
        headers.insert(header::AUTHORIZATION, value);
        scrapes.check(source(), &headers).is_ok()
    };
    // Open to others, so not taken; then private, and it is.
    assert!(reload_token(&scrapes, &path, false));
    assert!(accepts(DASHBOARD));
    write(&format!("{SCRAPER}\n"), 0o600);
    assert!(!reload_token(&scrapes, &path, true));
    assert!(accepts(SCRAPER) && !accepts(DASHBOARD));
    // Losing the file keeps the last token.
    std::fs::remove_file(&path).unwrap();
    assert!(reload_token(&scrapes, &path, false));
    assert!(accepts(SCRAPER));
}
