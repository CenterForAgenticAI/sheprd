#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn a_new_webhook_is_signed_json_with_the_triggers_events() {
    let body = create_body(
        "https://h.x.relay.test/h/tok",
        "sec",
        &["workflow_run".into()],
    );
    assert_eq!(body["config"]["content_type"], "json");
    assert_eq!(body["config"]["secret"], "sec");
    assert_eq!(body["config"]["insecure_ssl"], "0");
    assert_eq!(body["events"], json!(["workflow_run"]));
    assert_eq!(create_body("u", "s", &[])["events"], json!(["*"]));
}

#[test]
fn hooks_and_deliveries_parse_from_githubs_json() {
    let hooks = parse_hooks(&json!([{
        "id": 7, "active": true, "events": ["push"],
        "config": { "url": "https://a.b/h/x", "content_type": "json" },
        "last_response": { "code": 503, "status": "", "message": "Invalid HTTP Response: 503" }
    }, { "nonsense": true }]));
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0].url, "https://a.b/h/x");
    assert_eq!(
        hooks[0].last_response.as_deref(),
        Some("Invalid HTTP Response: 503")
    );
    let sent = parse_deliveries(&json!([{
        "id": 1, "guid": "g1", "delivered_at": "2026-12-25T10:00:00Z", "status_code": 0,
        "redelivery": false
    }]));
    assert_eq!(sent[0].guid, "g1");
    assert_eq!(sent[0].status_code, 0);
}

#[test]
fn only_lost_unseen_recent_deliveries_are_asked_for_again_once_each() {
    let now = 100_000;
    let sent = |id, guid: &str, at, code| Sent {
        id,
        guid: guid.into(),
        delivered_at: at,
        status_code: code,
        event: "push".into(),
    };
    let list = [
        sent(1, "lost", now - 600, 0),
        sent(2, "lost", now - 300, 503),
        sent(3, "ok", now - 300, 202),
        sent(4, "later-ok", now - 900, 0),
        sent(5, "later-ok", now - 100, 200),
        sent(6, "old", now - CATCH_UP_SECONDS - 1, 0),
        sent(7, "refused", now - 50, 401),
        sent(8, "seen", now - 50, 502),
        sent(9, "other", now - 700, 0),
        sent(10, "full", now - 100, 429),
    ];
    let ids = to_redeliver(&list, now, |guid| guid == "seen")
        .into_iter()
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(ids, [9, 2, 10]);
    // The store is not read for what got through, or is too old.
    let asked = std::cell::RefCell::new(Vec::new());
    to_redeliver(&list, now, |guid| {
        asked.borrow_mut().push(guid.to_owned());
        false
    });
    assert_eq!(
        asked.into_inner(),
        ["lost", "lost", "seen", "other", "full"]
    );
}

/// As GitHub really answered for a ping to an unreachable host: an id past
/// 2^53, nanoseconds, and 502 rather than 0 for "failed to connect to host".
#[test]
fn a_real_failed_ping_parses_and_is_asked_for_again() {
    let body = r#"[
      {"id":3861650420094992384,"guid":"d9851a7a-008b-11f2-9324-2ffb067c3626",
       "delivered_at":"2026-12-25T17:51:45.72714637Z","redelivery":false,"duration":0.03,
       "status":"failed to connect to host","status_code":502,"event":"ping","action":null,
       "installation_id":null,"repository_id":1,"throttled_at":null}
    ]"#;
    let sent = parse_deliveries(&serde_json::from_str(body).unwrap());
    assert_eq!(sent[0].id, 3_861_650_420_094_992_384);
    assert_eq!(sent[0].status_code, 502);
    let now = sent[0].delivered_at + 60;
    assert_eq!(
        to_redeliver(&sent, now, |_| false),
        [(
            3_861_650_420_094_992_384,
            "d9851a7a-008b-11f2-9324-2ffb067c3626".to_owned()
        )]
    );
}

#[test]
fn the_next_page_is_the_one_the_link_header_names() {
    let printed = b"HTTP/2.0 200 OK\r\nContent-Type: application/json\r\nLink: <https://api.github.com/repositories/1/hooks/9/deliveries?per_page=100&cursor=v1_386>; rel=\"next\"\r\n\r\n[]";
    let (headers, body) = split_headers(printed);
    let headers = std::str::from_utf8(headers).unwrap();
    assert_eq!(next_cursor(headers).as_deref(), Some("v1_386"));
    assert_eq!(body, b"[]");
    for none in [
        "HTTP/2.0 200 OK",
        "Link: <https://x/y?cursor=a>; rel=\"prev\"",
        "Link: <https://x/y?cursor=a/../b>; rel=\"next\"",
    ] {
        assert_eq!(next_cursor(none), None, "{none}");
    }
}

#[test]
fn a_webhook_is_checked_against_what_the_trigger_needs() {
    let url = "https://a.b/h/x";
    let parsed = |change: fn(&mut Value)| {
        let mut hook = json!({
            "id": 7, "active": true, "events": ["push", "workflow_run"],
            "config": { "url": "https://a.b/h/x", "content_type": "json",
                        "insecure_ssl": "0", "secret": "********" }
        });
        change(&mut hook);
        parse_hooks(&json!([hook])).remove(0)
    };
    let events = ["workflow_run".to_owned(), "push".to_owned()];
    assert!(parsed(|_| {}).differs(url, &events).is_empty());
    for change in [
        (|hook: &mut Value| hook["active"] = json!(false)) as fn(&mut Value),
        |hook| hook["events"] = json!(["push"]),
        |hook| hook["config"]["url"] = json!("https://a.b/h/old"),
        |hook| hook["config"]["content_type"] = json!("form"),
        |hook| hook["config"]["insecure_ssl"] = json!("1"),
        |hook| {
            hook["config"].as_object_mut().unwrap().remove("secret");
        },
    ] {
        assert_eq!(parsed(change).differs(url, &events).len(), 1);
    }
    // No events named asks for every one.
    assert!(!parsed(|_| {}).differs(url, &[]).is_empty());
}
