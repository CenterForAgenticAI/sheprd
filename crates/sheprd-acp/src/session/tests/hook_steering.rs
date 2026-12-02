use super::*;

fn antigravity_ready() -> Harness {
    let mut cfg = config();
    cfg.agent = "Antigravity".to_owned();
    cfg.harness = Some(Agent::Antigravity);
    let mut harness = harness_with(cfg);
    harness.session.start();
    let initialize = harness.last_request("initialize");
    harness.respond(
        initialize["id"].as_i64().unwrap(),
        json!({"protocolVersion": 1}),
    );
    let new = harness.last_request("session/new");
    harness.respond(new["id"].as_i64().unwrap(), json!({"sessionId": "agy-1"}));
    harness
}

fn typed(harness: &mut Harness, text: &str) -> CommandId {
    harness.command(
        0,
        Command::Prompt {
            origin: None,
            text: text.to_owned(),
            attachments: Vec::new(),
        },
    )
}

fn steer_pop(harness: &mut Harness) -> Vec<String> {
    let (reply, answer) = bounded(1);
    harness.input(Input::SteerPop { reply });
    answer.recv().unwrap()
}

fn users(harness: &Harness) -> Vec<String> {
    harness
        .transcript()
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::User { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn steer_pop_discovers_hook_steering_and_delivers_without_cancelling_turn() {
    let mut harness = antigravity_ready();
    assert!(!harness.transcript().session.as_ref().unwrap().can_steer);

    let first = prompt(&mut harness, 0, "investigate the bug");
    // First hook probe (e.g., PreInvocation) enables hook steering dynamically.
    assert!(steer_pop(&mut harness).is_empty());
    assert!(harness.transcript().session.as_ref().unwrap().can_steer);

    let id = typed(&mut harness, "also check the tests");
    harness.command(0, Command::SendNow { id });
    // Must NOT cancel the running turn or send any native steer RPC.
    assert!(harness.sent().is_empty());
    assert_eq!(harness.transcript().queued.len(), 1);
    assert!(harness.transcript().queued[0].steered);
    assert_eq!(users(&harness), ["investigate the bug"]);

    // Next tool/invocation hook pops the steered prompt cleanly.
    let popped = steer_pop(&mut harness);
    assert_eq!(popped, vec!["also check the tests".to_owned()]);
    assert!(harness.transcript().queued.is_empty());
    assert_eq!(
        users(&harness),
        ["investigate the bug", "also check the tests"]
    );
    assert_eq!(
        harness.prompts.borrow().last().unwrap(),
        "also check the tests"
    );

    // A second hook call sees an empty queue.
    assert!(steer_pop(&mut harness).is_empty());
    harness.respond(first, json!({"stopReason": "end_turn"}));
    assert!(harness.sent().is_empty());
}

#[test]
fn multiple_hook_steers_pop_in_fifo_order_and_deduplicate_echoes() {
    let mut harness = antigravity_ready();
    prompt(&mut harness, 0, "start");
    assert!(steer_pop(&mut harness).is_empty());

    let a = typed(&mut harness, "first steer");
    let b = typed(&mut harness, "second steer");
    harness.command(0, Command::SendNow { id: a });
    harness.command(0, Command::SendNow { id: b });

    let popped = steer_pop(&mut harness);
    assert_eq!(
        popped,
        vec!["first steer".to_owned(), "second steer".to_owned()]
    );
    assert_eq!(users(&harness), ["start", "first steer", "second steer"]);

    // Mid-turn UserMessageChunk echoes (single or split chunks) are deduplicated.
    for chunk in ["first ", "steer", "second steer"] {
        harness.input(Input::Agent(
            HarnessId::default(),
            Inbound::Notification {
                method: "session/update".to_owned(),
                params: json!({
                    "sessionId": "agy-1",
                    "update": {
                        "sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": chunk},
                    }
                }),
            },
        ));
    }
    assert_eq!(users(&harness), ["start", "first steer", "second steer"]);
}

#[test]
fn unpopped_hook_steer_runs_as_next_prompt_when_turn_ends() {
    let mut harness = antigravity_ready();
    let first = prompt(&mut harness, 0, "one");
    assert!(steer_pop(&mut harness).is_empty());

    let id = typed(&mut harness, "follow up");
    harness.command(0, Command::SendNow { id });
    assert!(harness.transcript().queued[0].steered);

    // Turn ends before any hook fires: falls back to normal next prompt.
    harness.respond(first, json!({"stopReason": "end_turn"}));
    let next = harness.last_request("session/prompt");
    assert_eq!(next["params"]["prompt"][0]["text"], "follow up");
    assert!(harness.transcript().queued.is_empty());
    assert_eq!(users(&harness), ["one", "follow up"]);
}

#[test]
fn cancelling_turn_clears_pending_hook_steers_and_holds_queue() {
    let mut harness = antigravity_ready();
    prompt(&mut harness, 0, "one");
    assert!(steer_pop(&mut harness).is_empty());

    let id = typed(&mut harness, "steer me");
    harness.command(0, Command::SendNow { id });
    assert!(harness.transcript().queued[0].steered);

    harness.command(0, Command::Cancel);
    harness.last_request("session/cancel");
    assert!(harness.transcript().queued[0].held);
    assert!(!harness.transcript().queued[0].steered);
    assert!(steer_pop(&mut harness).is_empty());
}

#[test]
fn native_steering_harness_ignores_hook_steer_probes() {
    let mut harness = harness_with(config());
    harness.session.start();
    let initialize = harness.last_request("initialize");
    harness.respond(
        initialize["id"].as_i64().unwrap(),
        json!({"protocolVersion": 1, "agentCapabilities": {"_meta": {crate::harness::steer::CAPABILITY: true}}}),
    );
    let new = harness.last_request("session/new");
    harness.respond(new["id"].as_i64().unwrap(), json!({"sessionId": "s1"}));

    prompt(&mut harness, 0, "one");
    assert!(steer_pop(&mut harness).is_empty());
    let id = typed(&mut harness, "two");
    harness.command(0, Command::SendNow { id });
    // Still uses native herdr/steer, not hook steering.
    let request = harness.last_request(crate::harness::steer::METHOD);
    assert_eq!(request["params"]["id"], json!(id.0));
    assert!(steer_pop(&mut harness).is_empty());
}
