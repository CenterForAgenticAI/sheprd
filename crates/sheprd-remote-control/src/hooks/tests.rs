#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn token() -> String {
    "a".repeat(TOKEN_LEN)
}

fn delivery() -> Delivery {
    Delivery {
        token: token(),
        headers: vec![("x-github-event".into(), "workflow_run".into())],
        query: Some("a=1".into()),
        sender: Some("203.0.113.7:51000".into()),
        received_at: 1_766_000_000,
    }
}

#[test]
fn a_token_is_43_base64url_characters() {
    assert!(valid_token(&token()));
    assert!(valid_token(&format!("{}-_", "Z9".repeat(20) + "x")));
    assert!(!valid_token(&"a".repeat(TOKEN_LEN - 1)));
    assert!(!valid_token(&"a".repeat(TOKEN_LEN + 1)));
    assert!(!valid_token(&format!("{}/", "a".repeat(TOKEN_LEN - 1))));
    assert!(!valid_token(&format!("{}=", "a".repeat(TOKEN_LEN - 1))));
}

#[test]
fn a_delivery_and_its_body_cross_the_socket_whole() {
    let body = br#"{"action":"completed"}"#;
    let bytes = encode_delivery(&delivery(), body).unwrap();
    let (read, read_body) = read_delivery(&mut bytes.as_slice()).unwrap();
    assert_eq!(read, delivery());
    assert_eq!(read_body, body);
}

#[test]
fn bodies_over_the_limit_are_refused_on_both_sides() {
    let body = vec![0; MAX_BODY + 1];
    assert!(encode_delivery(&delivery(), &body).is_err());
    // A writer that ignored the limit still cannot make the reader allocate.
    let meta = serde_json::to_vec(&delivery()).unwrap();
    let mut bytes = Vec::new();
    frame(&meta, &mut bytes).unwrap();
    bytes.extend_from_slice(&u32::MAX.to_be_bytes());
    assert!(read_delivery(&mut bytes.as_slice()).is_err());
}

#[test]
fn a_malformed_delivery_is_refused() {
    let mut bad = delivery();
    bad.token = "../etc".into();
    let bytes = encode_delivery(&bad, b"").unwrap();
    assert!(read_delivery(&mut bytes.as_slice()).is_err());
    let mut many = delivery();
    many.headers = vec![("a".into(), "b".into()); MAX_HEADERS + 1];
    let bytes = encode_delivery(&many, b"").unwrap();
    assert!(read_delivery(&mut bytes.as_slice()).is_err());
    let mut junk = Vec::new();
    frame(b"not json", &mut junk).unwrap();
    assert!(read_delivery(&mut junk.as_slice()).is_err());
    assert!(read_delivery(&mut [0u8, 0].as_slice()).is_err());
}

#[test]
fn answers_round_trip_and_only_planned_statuses_are_allowed() {
    let mut out = Vec::new();
    write_answer(&mut out, Answer { status: 404 }).unwrap();
    let length = u32::from_be_bytes(out[..4].try_into().unwrap()) as usize;
    let answer = decode_answer(&out[4..4 + length]).unwrap();
    assert_eq!(answer, Answer { status: 404 });
    assert!(answer.is_allowed());
    // GitHub's addresses are not known yet: asked for again later.
    assert!(Answer { status: 503 }.is_allowed());
    assert!(!Answer { status: 500 }.is_allowed());
    assert!(!Answer { status: 302 }.is_allowed());
    assert!(decode_answer(&[b' '; MAX_ANSWER + 1]).is_err());
}

#[test]
fn only_a_sheprd_hooks_url_names_a_computer() {
    let token = "t".repeat(TOKEN_LEN);
    let host = "abcdefghij.aaaabbbbccccdddd.zone.test";
    assert_eq!(
        url_host(&format!(
            "https://ABCDEFGHIJ.aaaabbbbccccdddd.zone.test/h/{token}"
        )),
        Some(host.to_owned())
    );
    for url in [
        format!("http://{host}/h/{token}"),
        format!("https://{host}/h/{token}?x=1"),
        format!("https://{host}/h/short"),
        format!("https://{host}:8443/h/{token}"),
        format!("https://me:pass@{host}/h/{token}"),
        format!("https://ci.example.com/h/{token}"),
        format!("https://abcdefghij.example.com/h/{token}"),
        format!("https://abcdefghij.aaaabbbbccccdddd/h/{token}"),
    ] {
        assert_eq!(url_host(&url), None, "{url}");
    }
}
