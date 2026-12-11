//! `/api/v2/load/history`: a phone reads the computer's busy peaks.

use super::*;
use serde_json::Value;
use std::time::SystemTime;

fn with_bearer(token: &str, mut request: HttpRequest<Body>) -> HttpRequest<Body> {
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    request
}

#[tokio::test]
async fn the_history_needs_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    assert_eq!(
        send(&state, get("/api/v2/load/history?range=24h")).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_phone_reads_the_range_it_asks_for() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (_, token) = signed_in(&state, 1);
    state.load_history.record(SystemTime::now(), 40, 70);
    let request = with_bearer(&token, get("/api/v2/load/history?range=7d"));
    let (status, _, body) = send(&state, request).await;
    assert_eq!(status, StatusCode::OK);
    let view: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(view["step_minutes"], 240);
    let cpu = view["cpu"].as_array().unwrap();
    assert_eq!(cpu.len(), 42);
    assert_eq!(cpu.last(), Some(&Value::from(40)));
    assert_eq!(
        view["memory"].as_array().unwrap().last(),
        Some(&Value::from(70))
    );
    assert_eq!(cpu[0], Value::Null);
}

#[tokio::test]
async fn an_unknown_range_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (_, token) = signed_in(&state, 1);
    let request = with_bearer(&token, get("/api/v2/load/history?range=1y"));
    assert_eq!(send(&state, request).await.0, StatusCode::BAD_REQUEST);
}
