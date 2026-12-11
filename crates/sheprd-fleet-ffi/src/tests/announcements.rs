//! The phone's announcement call: refused unless signed, and strict about
//! what it is asked.

use super::*;

fn request(platform: &str) -> Value {
    let file = json!({
        "kind": "sheprd-announcements", "version": 1, "serial": 1, "expires": u64::MAX,
        "messages": [{ "id": "a", "published": 0, "level": "info", "title": "Hello" }],
    });
    json!({
        "call": "current_announcement",
        "file": sync::text(&serde_json::to_vec(&file).unwrap()),
        "openpgp": null,
        "ed25519": sync::text(&[7u8; 64]),
        "now": 10,
        "kept": null,
        "platform": platform,
        "version": "20261209.1",
        "closed": null,
    })
}

#[test]
fn an_unsigned_file_shows_nothing_and_says_why() {
    let error = refused(&request("ios"));
    assert_eq!(error["kind"], "announcements");
    assert!(
        error["message"].as_str().unwrap().contains("no signature"),
        "{error}"
    );
}

#[test]
fn an_unknown_platform_is_not_a_call() {
    assert_eq!(refused(&request("toaster"))["kind"], "request");
}

#[test]
fn an_oversized_closed_id_is_out_of_bounds() {
    let mut call = request("ios");
    call["closed"] = json!({ "published": 1, "id": "x".repeat(sheprd_announcements::MAX_ID + 1) });
    assert_eq!(refused(&call)["kind"], "bounds");
}
