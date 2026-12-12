use super::*;
use crate::control::{
    Request, Response,
    usage::{Percent, ProviderReading, ProviderUsage, UsageWindow, WindowKind},
};

fn sample_usage() -> ProviderUsage {
    ProviderUsage {
        enabled: true,
        updated_ms: Some(1_760_000_000_000),
        busy: false,
        error: None,
        providers: vec![ProviderReading {
            id: "claude".into(),
            name: "Claude".into(),
            email: Some("dev@example.com".into()),
            plan: Some("Max".into()),
            windows: vec![UsageWindow {
                kind: WindowKind::Weekly,
                label: "Weekly".into(),
                used_percent: Percent::from_f32(84.5),
                resets_at_ms: Some(1_760_300_000_000),
                length_seconds: Some(604_800),
            }],
            balances: Vec::new(),
            error: None,
            access_needed: false,
            dashboard_url: Some("https://claude.ai/settings/usage".into()),
            status_url: None,
        }],
    }
}

#[tokio::test]
async fn usage_routes_require_auth_and_serve_desktop_snapshot_with_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (stop, _) = tokio::sync::watch::channel(false);

    // Unauthenticated requests are rejected.
    let (status, _, _) = send(&state, get("/api/v2/usage")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(&state, post("/api/v2/usage/refresh", json!({}))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Desktop publishes its snapshot over the control socket.
    let snapshot = sample_usage();
    let answer = crate::server::answer_for_tests(
        &state,
        &stop,
        Request::Usage {
            snapshot: snapshot.clone(),
        },
    );
    assert_eq!(
        answer,
        Response::Usage {
            refresh_requested: false
        }
    );

    // Paired phone reads it.
    let (_, token) = signed_in(&state, 1);
    let (status, _, body) = send(&state, terminal::authorized(get("/api/v2/usage"), &token)).await;
    assert_eq!(status, StatusCode::OK);
    let got: ProviderUsage = serde_json::from_str(&body).unwrap();
    assert_eq!(got, snapshot);

    // Phone requests a refresh: response marks busy and next desktop report picks it up once.
    let (status, _, body) = send(
        &state,
        terminal::authorized(post("/api/v2/usage/refresh", json!({})), &token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let refreshing: ProviderUsage = serde_json::from_str(&body).unwrap();
    assert!(refreshing.busy);

    let next = crate::server::answer_for_tests(
        &state,
        &stop,
        Request::Usage {
            snapshot: snapshot.clone(),
        },
    );
    assert_eq!(
        next,
        Response::Usage {
            refresh_requested: true
        }
    );

    let after = crate::server::answer_for_tests(&state, &stop, Request::Usage { snapshot });
    assert_eq!(
        after,
        Response::Usage {
            refresh_requested: false
        }
    );
}

#[tokio::test]
async fn usage_activity_requires_auth_and_checks_its_range() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (status, _, _) = send(&state, get("/api/v2/usage/activity?range=7d")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, token) = signed_in(&state, 1);
    let (status, _, _) = send(
        &state,
        terminal::authorized(get("/api/v2/usage/activity?range=1y"), &token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn your_use_and_its_card_need_a_signed_in_device() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    for path in ["/api/v2/usage/you", "/api/v2/usage/you/card?range=7d"] {
        let (status, _, _) = send(&state, get(path)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
    // A bad range is refused before anything is read.
    let (_, token) = signed_in(&state, 1);
    let (status, _, _) = send(
        &state,
        terminal::authorized(get("/api/v2/usage/you/card?range=1y"), &token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn chat_credit_needs_a_device_a_chat_and_a_bounded_draft() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let body = |draft: &str| {
        axum::http::Request::post("/api/v2/chat/p1/credit")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "draft": draft }).to_string(),
            ))
            .unwrap()
    };
    let (status, _, _) = send(&state, body("")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, token) = signed_in(&state, 1);
    let (status, _, _) = send(&state, terminal::authorized(body("fix the typo"), &token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no such chat");
    // A full draft of characters JSON escapes is still read.
    let escaped = "\n".repeat(chat_credit::MAX_DRAFT);
    let (status, _, _) = send(&state, terminal::authorized(body(&escaped), &token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "read, then no such chat");
    let long = "x".repeat(chat_credit::MAX_DRAFT + 1);
    let (status, _, _) = send(&state, terminal::authorized(body(&long), &token)).await;
    assert_eq!(
        status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "checked before the chat"
    );
}
