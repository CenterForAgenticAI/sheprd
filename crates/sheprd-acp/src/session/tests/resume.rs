//! `--resume`: continuing a session, never replacing it with a new one.

use super::*;

#[test]
fn resume_refuses_a_new_session_when_the_agent_cannot_continue() {
    let mut harness = harness_with(Config {
        load: Some("old".to_owned()),
        require_load: true,
        ..config()
    });
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(id, json!({"protocolVersion": 1, "agentCapabilities": {}}));
    let sent = harness.sent();
    assert!(
        sent.iter().all(|message| message["method"] != "session/new"
            && message["method"] != "session/load"
            && message["method"] != "session/resume"),
        "{sent:?}"
    );
    assert!(matches!(harness.transcript().status, Status::Failed { .. }));
    assert_eq!(harness.notices()[0].0, NoticeLevel::Error);
    assert!(harness.opened.borrow().is_empty());
}

#[test]
fn resume_continues_a_session_the_agent_can_load() {
    let mut harness = harness_with(Config {
        load: Some("old".to_owned()),
        require_load: true,
        ..config()
    });
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}}}}),
    );
    let load = harness.last_request("session/load");
    harness.respond(load["id"].as_i64().unwrap(), json!({}));
    assert_eq!(*harness.opened.borrow(), ["old"]);
}

#[test]
fn a_new_session_reports_its_id_once_open() {
    let mut harness = harness_with(config());
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(id, json!({"protocolVersion": 1, "agentCapabilities": {}}));
    let new = harness.last_request("session/new");
    assert!(harness.opened.borrow().is_empty());
    harness.respond(new["id"].as_i64().unwrap(), json!({"sessionId": "fresh"}));
    assert_eq!(*harness.opened.borrow(), ["fresh"]);
}

#[test]
fn resume_only_agents_continue_the_same_session_and_show_the_saved_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = checkpoint::started(dir.path(), false);
    let new = h.last_request("session/new");
    h.respond(new["id"].as_i64().unwrap(), json!({"sessionId":"s1"}));
    let _sub = h.subscribe(7, false, None);
    let turn = prompt(&mut h, 7, "before close");
    h.agent_says("answer on disk");
    h.respond(turn, json!({"stopReason":"end_turn"}));
    drop(h);

    let mut h = harness_with(Config {
        load: Some("s1".to_owned()),
        require_load: true,
        ..config()
    });
    h.session.keep_history(dir.path().to_owned());
    h.session.start();
    let init = h.last_request("initialize");
    h.respond(
        init["id"].as_i64().unwrap(),
        json!({
            "protocolVersion":1, "agentCapabilities":{"sessionCapabilities":{"resume":{}}}
        }),
    );
    let resume = h.last_request("session/resume");
    assert_eq!(resume["params"]["sessionId"], "s1");
    assert!(h.transcript().entries.is_empty());
    h.respond(resume["id"].as_i64().unwrap(), json!({}));
    assert_eq!(*h.opened.borrow(), ["s1"]);
    assert!(
        h.transcript()
            .entries
            .iter()
            .any(|entry| entry.kind.text() == Some("answer on disk"))
    );
    assert!(
        !h.sent()
            .iter()
            .any(|m| m["method"] == "session/new" || m["method"] == "session/prompt")
    );
}
