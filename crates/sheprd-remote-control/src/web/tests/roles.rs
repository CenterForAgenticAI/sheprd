//! `/api/v2/roles`: a phone lists the computer's roles.

use super::*;
use serde_json::Value;

#[tokio::test]
async fn a_signed_in_phone_lists_the_roles_with_their_instructions() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    assert_eq!(
        send(&state, get("/api/v2/roles")).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (_, token) = signed_in(&state, 1);
    let mut request = get("/api/v2/roles");
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    let (status, _, body) = send(&state, request).await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_str(&body).unwrap();
    let auditor = body["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|role| role["id"] == "security-auditor")
        .expect("Sheprd ships this one");
    assert!(!auditor["instructions"].as_str().unwrap().is_empty());
    assert!(auditor["icon"].is_string() && auditor["color"].is_string());
}
