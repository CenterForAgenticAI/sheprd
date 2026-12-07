use super::*;

const TIMEOUT_NOW: Duration = Duration::from_secs(1);

/// A creation's request stays while Git runs, past the 30 s other requests
/// get, and is dropped unanswered once its caller withdraws it, its host
/// changes, or the creation's own deadline passes.
#[test]
fn a_creation_is_dropped_unanswered_once_withdrawn_or_overdue() {
    let running = Duration::from_secs(45);
    assert!(abandoned(true, true, running, TIMEOUT));
    assert!(!abandoned(true, true, running, CREATE_TIMEOUT));
    assert!(abandoned(true, false, TIMEOUT_NOW, CREATE_TIMEOUT));
    assert!(abandoned(false, true, TIMEOUT_NOW, CREATE_TIMEOUT));
    assert!(abandoned(true, true, CREATE_TIMEOUT, CREATE_TIMEOUT));
}

/// An oversized reply is replaced by a fixed, bounded refusal.
#[test]
fn an_oversized_reply_is_bounded() {
    let response = Response::done("x".repeat(remote::MAX_REPLY * 2));
    let encoded = encode(&response);
    assert!(encoded.len() <= remote::MAX_REPLY);
    let decoded: Response = serde_json::from_str(&encoded).unwrap();
    assert!(matches!(decoded, Response::Error { .. }));
}
