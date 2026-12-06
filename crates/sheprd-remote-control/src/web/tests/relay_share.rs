//! `PUT /api/relay/shared`: a phone shares the relays its person added
//! with a listen token, so this computer listens there too.

use super::*;
use serde_json::{Value, json};

fn put(token: &str, body: &Value) -> HttpRequest<Body> {
    HttpRequest::put("/api/relay/shared")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, ORIGIN)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn with_relays(dir: &std::path::Path) -> Shared {
    let mut state = state(dir);
    let relays = Arc::new(crate::relay::Relays::load(dir, Vec::new()).unwrap());
    Arc::get_mut(&mut state).unwrap().relay = Some(relays);
    state
}

#[tokio::test]
async fn a_phones_private_relay_and_token_are_kept_as_its_own_source() {
    let dir = tempfile::tempdir().unwrap();
    let state = with_relays(dir.path());
    let (device, token) = signed_in(&state, 3);
    let body = json!({
        "relays": ["https://private.example.org"],
        "tokens": {"https://private.example.org": "0123456789abcdef-private"},
    });
    let (status, _, answer) = send(&state, put(&token, &body)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["relays"], json!(["https://private.example.org"]));

    let file = crate::relay::shared::file(dir.path());
    let kept = std::fs::read_to_string(&file).unwrap();
    let source = crate::control::relays::phone_source(&device.0);
    assert!(kept.contains(&source), "{kept}");
    assert!(kept.contains("0123456789abcdef-private"));

    // While the phone stays paired its relays stay; once it is gone, so
    // are they and their token.
    let relay = state.relay.clone().unwrap();
    let still = source.clone();
    tokio::task::spawn_blocking(move || relay.keep_sources(|kept| kept == still))
        .await
        .unwrap()
        .unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains(&source));
    let relay = state.relay.clone().unwrap();
    tokio::task::spawn_blocking(move || relay.keep_sources(|source| !source.starts_with("phone:")))
        .await
        .unwrap()
        .unwrap();
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(!kept.contains("private"), "{kept}");
}

#[tokio::test]
async fn a_bad_relay_or_token_or_no_session_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let state = with_relays(dir.path());
    let (_, token) = signed_in(&state, 4);
    let short = json!({
        "relays": ["https://private.example.org"],
        "tokens": {"https://private.example.org": "short"},
    });
    assert_eq!(
        send(&state, put(&token, &short)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let plaintext = json!({
        "relays": ["http://localhost"],
        "tokens": {"http://localhost": "0123456789abcdef-private"},
    });
    assert_eq!(
        send(&state, put(&token, &plaintext)).await.0,
        StatusCode::BAD_REQUEST
    );
    let bad = json!({"relays": ["not a relay"]});
    assert_eq!(
        send(&state, put(&token, &bad)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&state, put("nope", &json!({"relays": []}))).await.0,
        StatusCode::UNAUTHORIZED
    );
}
