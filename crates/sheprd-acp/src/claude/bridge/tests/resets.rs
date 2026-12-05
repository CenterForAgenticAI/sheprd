use super::*;

const CLEARED: &str = "b9d639a6-cea2-4263-878e-dac17ed4a3a7";

/// What Claude Code 2.1 sends when `/clear` runs, cut down.
fn conversation_reset() -> Value {
    json!({
        "type": "conversation_reset",
        "new_conversation_id": "88d4eb2e-f13c-49f3-911f-266a883263f4",
        "trigger": "clear",
        "session_id": SESSION,
    })
}

fn init(session: &str) -> Value {
    json!({"type": "system", "subtype": "init", "session_id": session, "permissionMode": "default"})
}

/// The reset an out tells the session of.
fn told(out: &Out) -> reset::Reset {
    match out {
        Out::Session(Inbound::Notification { method, params }) if method == reset::METHOD => {
            serde_json::from_value(params.clone()).unwrap()
        }
        other => panic!("expected a reset, got {other:?}"),
    }
}

/// `/clear`'s own result, which carries no usage.
fn cleared_result(session: &str) -> Value {
    json!({
        "type": "result", "subtype": "success", "is_error": false, "stop_reason": null,
        "session_id": session, "total_cost_usd": 0, "local_command": "clear",
        "usage": {"input_tokens": 0, "output_tokens": 0, "iterations": []},
        "modelUsage": {},
    })
}

#[test]
fn clear_moves_the_chat_to_the_session_claude_continues_in() {
    let mut bridge = opened();
    prompt(&mut bridge, 2, "/clear");
    assert!(bridge.on_harness(&conversation_reset()).is_empty());
    let outs = bridge.on_harness(&init(CLEARED));
    let told = told(&outs[0]);
    assert_eq!(told.session_id, SESSION);
    assert_eq!(told.new_session_id.as_deref(), Some(CLEARED));
    assert!(bridge.on_harness(&init(CLEARED)).is_empty(), "told once");
    let outs = bridge.on_harness(&cleared_result(CLEARED));
    assert!(response(&outs[0], 2).is_ok(), "{outs:?}");
    let next = prompt(&mut bridge, 3, "hi");
    assert_eq!(claude(&next[0])["session_id"], CLEARED);
}

#[test]
fn a_reset_claude_names_no_new_session_for_keeps_the_session() {
    let mut bridge = opened();
    prompt(&mut bridge, 2, "/clear");
    bridge.on_harness(&conversation_reset());
    let outs = bridge.on_harness(&cleared_result(SESSION));
    let told = told(&outs[0]);
    assert_eq!(told.session_id, SESSION);
    assert_eq!(told.new_session_id, None);
    assert!(response(&outs[1], 2).is_ok());
    assert!(bridge.on_harness(&init(SESSION)).is_empty(), "no reset");
}

#[test]
fn an_init_without_a_reset_keeps_the_session() {
    let mut bridge = opened();
    assert!(
        bridge
            .on_harness(&init(CLEARED))
            .iter()
            .all(|out| !matches!(out, Out::Session(Inbound::Notification { method, .. }) if method == reset::METHOD))
    );
    let next = prompt(&mut bridge, 2, "hi");
    assert_eq!(claude(&next[0])["session_id"], SESSION);
}
