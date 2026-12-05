//! A prompt stays running while pi recovers from an error of its own: it
//! retries after a provider error, and compacts a conversation that no
//! longer fits the model before trying again.

use std::time::Instant;

use super::*;

/// What the provider answered when screenshots made the request too large.
const TOO_LARGE: &str = r#"413 {"type":"error","error":{"type":"request_too_large","message":"Request body too large."}}"#;

fn answer(outs: &[Out], id: i64) -> Option<&Result<Value, wire::Error>> {
    outs.iter().find_map(|out| match out {
        Out::Session(Inbound::Response {
            id: wire::RequestId::Number(answered),
            result,
        }) if *answered == id => Some(result),
        _ => None,
    })
}

fn notices(outs: &[Out]) -> Vec<(String, String)> {
    outs.iter()
        .filter_map(|out| match out {
            Out::Session(Inbound::Notification { method, params })
                if method == "session/update" && params["update"]["sessionUpdate"] == "notice" =>
            {
                let update = &params["update"];
                Some((
                    update["severity"].as_str().unwrap_or_default().to_owned(),
                    update["title"].as_str().unwrap_or_default().to_owned(),
                ))
            }
            _ => None,
        })
        .collect()
}

/// A bridge whose pi has been heard to settle.
fn settling() -> Bridge {
    let mut bridge = opened();
    assert!(
        bridge
            .on_harness(&json!({"type": "agent_settled"}))
            .is_empty()
    );
    bridge
}

fn too_large(bridge: &mut Bridge) -> Vec<Out> {
    bridge.on_harness(&json!({"type": "agent_end", "willRetry": false, "messages": [
        {"role": "assistant", "stopReason": "toolUse", "usage": {"input": 10, "output": 5, "cacheRead": 800, "cacheWrite": 2}},
        {"role": "assistant", "stopReason": "error", "errorMessage": TOO_LARGE,
            "usage": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0}},
    ]}))
}

fn compacting(bridge: &mut Bridge) -> Vec<Out> {
    bridge.on_harness(&json!({"type": "compaction_start", "reason": "overflow"}))
}

fn compacted(bridge: &mut Bridge) -> Vec<Out> {
    bridge.on_harness(&json!({"type": "compaction_end", "reason": "overflow",
        "result": {"summary": "Recording a screencast", "tokensBefore": 472_736},
        "aborted": false, "willRetry": true}))
}

fn answered_well(bridge: &mut Bridge) -> Vec<Out> {
    bridge.on_harness(&json!({"type": "agent_end", "willRetry": false, "messages": [
        {"role": "assistant", "stopReason": "stop", "usage": {"input": 20, "output": 7, "cacheRead": 100, "cacheWrite": 3}},
    ]}))
}

#[test]
fn a_turn_too_large_for_the_model_runs_on_while_pi_compacts_and_retries() {
    let mut bridge = settling();
    prompt(&mut bridge, 2);
    assert!(answer(&too_large(&mut bridge), 2).is_none(), "pi recovers");
    let outs = compacting(&mut bridge);
    let [(severity, text)] = notices(&outs).try_into().unwrap();
    assert_eq!(severity, "warning");
    assert!(text.contains("compacting") && text.contains("request_too_large"));
    let outs = compacted(&mut bridge);
    assert_eq!(
        notices(&outs)[0].1,
        "pi compacted the conversation and is retrying."
    );
    assert!(
        bridge
            .on_harness(&json!({"type": "agent_start"}))
            .is_empty()
    );
    assert!(
        answer(&answered_well(&mut bridge), 2).is_none(),
        "until pi settles"
    );
    let outs = bridge.on_harness(&json!({"type": "agent_settled"}));
    let answer = answer(&outs, 2).unwrap().as_ref().unwrap();
    assert_eq!(answer["stopReason"], "end_turn");
    let tokens = crate::project::tokens(answer).unwrap();
    assert_eq!(
        (tokens.input, tokens.cached, tokens.output),
        (35, 900, 12),
        "every run's tokens"
    );
}

#[test]
fn a_first_turn_waits_for_a_pi_not_yet_heard_to_settle_while_it_compacts() {
    let mut bridge = opened();
    prompt(&mut bridge, 2);
    assert!(answer(&too_large(&mut bridge), 2).is_none());
    assert!(bridge.held_until.is_some(), "a while to go on");
    compacting(&mut bridge);
    assert!(bridge.next_tick().is_none(), "however long it compacts");
    compacted(&mut bridge);
    bridge.on_harness(&json!({"type": "agent_start"}));
    let outs = answered_well(&mut bridge);
    assert_eq!(
        answer(&outs, 2).unwrap().as_ref().unwrap()["stopReason"],
        "end_turn"
    );
}

#[test]
fn a_compaction_that_fails_ends_the_turn_with_the_error_once_pi_settles() {
    let mut bridge = settling();
    prompt(&mut bridge, 2);
    too_large(&mut bridge);
    compacting(&mut bridge);
    let outs = bridge.on_harness(&json!({"type": "compaction_end", "reason": "overflow",
        "aborted": false, "willRetry": false, "errorMessage": "summary failed"}));
    assert_eq!(
        notices(&outs),
        [(
            "warning".to_owned(),
            "pi could not compact the conversation: summary failed".to_owned()
        )]
    );
    let outs = bridge.on_harness(&json!({"type": "agent_settled"}));
    assert_eq!(
        answer(&outs, 2).unwrap().as_ref().unwrap_err().message,
        TOO_LARGE
    );
}

#[test]
fn a_pi_too_old_to_settle_that_fails_to_compact_ends_the_turn_in_time() {
    let mut bridge = opened();
    prompt(&mut bridge, 2);
    too_large(&mut bridge);
    compacting(&mut bridge);
    assert!(bridge.held_until.is_none());
    bridge.on_harness(&json!({"type": "compaction_end", "reason": "overflow",
        "aborted": false, "willRetry": false, "errorMessage": "summary failed"}));
    assert!(bridge.held_until.is_some(), "a while again to go on");
    bridge.held_until = Some(Instant::now());
    let outs = bridge.tick();
    assert_eq!(
        answer(&outs, 2).unwrap().as_ref().unwrap_err().message,
        TOO_LARGE
    );
}

#[test]
fn a_turn_pi_retries_after_an_error_does_not_fail() {
    let mut bridge = opened();
    prompt(&mut bridge, 2);
    let outs = bridge.on_harness(
        &json!({"type": "agent_end", "willRetry": true, "messages": [
            {"role": "assistant", "stopReason": "error", "errorMessage": "529 overloaded"},
        ]}),
    );
    assert!(answer(&outs, 2).is_none());
    let outs = bridge.on_harness(&json!({"type": "auto_retry_start", "attempt": 1,
        "maxAttempts": 3, "delayMs": 2000, "errorMessage": "529 overloaded"}));
    assert_eq!(
        notices(&outs)[0].1,
        "Retrying after an error: 529 overloaded"
    );
    assert!(bridge.next_tick().is_none(), "however long the retry waits");
    bridge.on_harness(&json!({"type": "agent_start"}));
    // pi is not yet heard to settle, so the run that answers ends it.
    assert!(answer(&answered_well(&mut bridge), 2).unwrap().is_ok());
}

#[test]
fn cancelling_while_pi_recovers_ends_the_turn_cancelled() {
    let mut bridge = settling();
    prompt(&mut bridge, 2);
    too_large(&mut bridge);
    compacting(&mut bridge);
    let outs = bridge.on_session(Inbound::Notification {
        method: "session/cancel".to_owned(),
        params: json!({}),
    });
    assert_eq!(harness(&outs[0])["type"], "abort");
    bridge.on_harness(&json!({"type": "compaction_end", "reason": "overflow",
        "aborted": true, "willRetry": false}));
    let outs = bridge.on_harness(&json!({"type": "agent_settled"}));
    assert_eq!(
        answer(&outs, 2).unwrap().as_ref().unwrap()["stopReason"],
        "cancelled"
    );
}

#[test]
fn a_prompt_pi_is_still_busy_for_waits_its_turn() {
    let mut bridge = settling();
    let outs = bridge.on_session(request(
        2,
        "session/prompt",
        json!({"sessionId": SESSION, "prompt": [{"type": "text", "text": "proceed"}]}),
    ));
    let command = harness(&outs[0]).clone();
    assert_eq!(command["type"], "prompt");
    assert_eq!(command["streamingBehavior"], "followUp");
    let outs = bridge.on_harness(&done(&command, json!({"disposition": "queued"})));
    assert!(outs.is_empty(), "the run that takes it answers it");
    answered_well(&mut bridge);
    let outs = bridge.on_harness(&json!({"type": "agent_settled"}));
    assert!(answer(&outs, 2).unwrap().is_ok());
}

#[test]
fn a_prompt_an_extension_handles_ends_at_once() {
    let mut bridge = settling();
    let outs = bridge.on_session(request(
        2,
        "session/prompt",
        json!({"sessionId": SESSION, "prompt": [{"type": "text", "text": "/note hi"}]}),
    ));
    let command = harness(&outs[0]).clone();
    let outs = bridge.on_harness(&done(&command, json!({"disposition": "handled"})));
    assert_eq!(
        answer(&outs, 2).unwrap().as_ref().unwrap()["stopReason"],
        "end_turn"
    );
}
