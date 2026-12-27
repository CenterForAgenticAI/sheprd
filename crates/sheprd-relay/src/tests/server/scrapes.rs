//! `/metrics` over HTTP: on its own port, beside the relay's routes, and
//! what it must never say.

use super::*;
use crate::{
    ops::Scrapes,
    secret::Secret,
    serve::scrape::{port, reload_token, without_token},
};
use axum::{
    body::Body,
    extract::connect_info::MockConnectInfo,
    http::{Request, StatusCode, header},
    response::Response,
};
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

const SCRAPER: &str = "a metrics token of enough length";

async fn get(router: &axum::Router, uri: &str, bearer: Option<&str>) -> Response {
    let mut request = Request::get(uri);
    if let Some(bearer) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
    }
    let request = request.body(Body::empty()).unwrap();
    router.clone().oneshot(request).await.unwrap()
}

async fn text(response: Response) -> String {
    let body = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(body.to_vec()).unwrap()
}

fn hub() -> Arc<Hub> {
    Arc::new(Hub::new(Limits::default(), crate::hub::Access::Open))
}

fn guarded(token: &str) -> Arc<Scrapes> {
    Arc::new(Scrapes::guarded(Secret::new(token.as_bytes()).unwrap()))
}

/// The relay's public routes, reached from `address`.
fn public(options: &Options, address: [u8; 4]) -> (axum::Router, Arc<Hub>) {
    let (router, hub) = app(options, None).unwrap();
    let peer = MockConnectInfo(SocketAddr::from((address, 1)));
    (router.layer(peer), hub)
}

#[tokio::test]
async fn the_port_honours_its_token() {
    let hub = hub();
    let app = port(Arc::clone(&hub), guarded(SCRAPER));
    for bearer in [None, Some("wrong"), Some("")] {
        let refused = get(&app, "/metrics", bearer).await;
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(refused.headers()[header::WWW_AUTHENTICATE], "Bearer");
        assert!(!text(refused).await.contains("sheprd_relay"));
    }
    // A token in the URL is never read, so none is ever logged there.
    let query = format!("/metrics?token={}", SCRAPER.replace(' ', "+"));
    assert_eq!(
        get(&app, &query, None).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let allowed = get(&app, "/metrics", Some(SCRAPER)).await;
    assert_eq!(allowed.status(), StatusCode::OK);
    assert_eq!(
        allowed.headers()[header::CONTENT_TYPE],
        crate::ops::metrics::CONTENT_TYPE
    );
    let text = text(allowed).await;
    assert!(text.contains("\nsheprd_relay_sessions 0\n"));
    assert!(text.contains("sheprd_relay_auth_failures_total{reason=\"metrics_token\"} 4"));
}

#[test]
fn a_port_without_a_token_is_open_on_loopback_and_closed_elsewhere() {
    let caller = "203.0.113.9".parse().unwrap();
    let none = axum::http::HeaderMap::new();
    let open = |options: &Options, address: &str| {
        without_token(options, address.parse().unwrap())
            .check(caller, &none)
            .is_ok()
    };
    let mut options = Options::default();
    assert!(open(&options, "127.0.0.1:9090"));
    assert!(open(&options, "[::1]:9090"));
    assert!(!open(&options, "0.0.0.0:9090"));
    assert!(!open(&options, "10.0.0.2:9090"));
    options.metrics_unauthenticated = true;
    assert!(open(&options, "0.0.0.0:9090"));
}

#[tokio::test]
async fn the_public_routes_serve_metrics_only_with_a_token() {
    // Unset, there is nothing there, whatever the port's own setting.
    let without = Options {
        metrics_unauthenticated: true,
        ..options(Limits::default())
    };
    let (router, _) = public(&without, [203, 0, 113, 1]);
    let absent = get(&router, "/metrics", None).await;
    assert_eq!(absent.status(), StatusCode::NOT_FOUND);

    let with = Options {
        metrics_token: Some(SecretString::from(SCRAPER)),
        ..options(Limits::default())
    };
    let (router, _) = public(&with, [203, 0, 113, 1]);
    for bearer in [None, Some("wrong"), Some(TOKEN)] {
        // The dashboard's token does not open the metrics.
        let refused = get(&router, "/metrics", bearer).await;
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    }
    let allowed = get(&router, "/metrics", Some(SCRAPER)).await;
    assert_eq!(allowed.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_banned_address_still_scrapes_with_the_token() {
    let options = Options {
        bans: vec!["203.0.113.0/24".parse().unwrap()],
        metrics_token: Some(SecretString::from(SCRAPER)),
        ..options(Limits::default())
    };
    let (router, _) = public(&options, [203, 0, 113, 1]);
    let info = get(&router, "/v1/info", None).await;
    assert_eq!(info.status(), StatusCode::FORBIDDEN);
    let scrape = get(&router, "/metrics", Some(SCRAPER)).await;
    assert_eq!(scrape.status(), StatusCode::OK);
}

#[test]
fn a_weak_metrics_token_stops_the_relay_from_starting() {
    let options = Options {
        metrics_token: Some(SecretString::from("short")),
        ..Options::default()
    };
    assert!(app(&options, None).is_err());
}

#[test]
fn a_changed_token_file_is_loaded_and_a_bad_one_is_not() {
    let dir = std::env::temp_dir().join(format!("sheprd-relay-rotate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("metrics-token");
    let (hub, scrapes) = (hub(), guarded(SCRAPER));
    let accepts = |token: &str| {
        let mut headers = axum::http::HeaderMap::new();
        let value = format!("Bearer {token}").parse().unwrap();
        headers.insert(header::AUTHORIZATION, value);
        scrapes
            .check("203.0.113.9".parse().unwrap(), &headers)
            .is_ok()
    };
    let mut last = None;
    std::fs::write(&file, format!("{SCRAPER}\n")).unwrap();
    reload_token(&hub, &scrapes, &file, &mut last);
    assert!(accepts(SCRAPER));
    let next = "the metrics token after it";
    std::fs::write(&file, next).unwrap();
    reload_token(&hub, &scrapes, &file, &mut last);
    assert!(accepts(next) && !accepts(SCRAPER));
    for bad in ["", "short"] {
        std::fs::write(&file, bad).unwrap();
        reload_token(&hub, &scrapes, &file, &mut last);
        assert!(accepts(next));
    }
    std::fs::remove_dir_all(&dir).unwrap();
    reload_token(&hub, &scrapes, &file, &mut last);
    assert!(accepts(next));
    let text = hub.exposition();
    assert!(text.contains("\nsheprd_relay_errors_total{kind=\"config_reload\"} 3\n"));
}
