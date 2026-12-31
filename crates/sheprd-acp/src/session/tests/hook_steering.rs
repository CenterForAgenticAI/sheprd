use sheprd_chat_protocol::{Attachment, encode_frame};

use super::*;

const SESSION: &str = "agy-1";

fn antigravity_ready() -> Harness {
    let mut cfg = config();
    cfg.agent = "Antigravity".to_owned();
    cfg.harness = Some(Agent::Antigravity);
    let mut harness = harness_with(cfg);
    harness.session.start();
    let initialize = harness.last_request("initialize");
    harness.respond(
        initialize["id"].as_i64().unwrap(),
        json!({
            "protocolVersion": 1,
            "agentCapabilities": {"promptCapabilities": {"image": true, "embeddedContext": true}},
        }),
    );
    let new = harness.last_request("session/new");
    harness.respond(new["id"].as_i64().unwrap(), json!({"sessionId": SESSION}));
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

fn steer_lease(harness: &mut Harness, session_id: Option<&str>) -> SteerLease {
    let (reply, answer) = bounded(1);
    harness.input(Input::SteerPop {
        reply,
        session_id: session_id.map(str::to_owned),
    });
    answer.recv().unwrap()
}

fn steer_pop_delivered(harness: &mut Harness, session_id: Option<&str>) -> Vec<String> {
    let lease = steer_lease(harness, session_id);
    if !lease.ids.is_empty() {
        harness.input(Input::SteerConfirm {
            delivered: true,
            epoch: lease.epoch,
            ids: lease.ids,
        });
    }
    lease.messages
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
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());
    assert!(harness.transcript().session.as_ref().unwrap().can_steer);

    let id = typed(&mut harness, "also check the tests");
    harness.command(0, Command::SendNow { id });
    // Must NOT cancel the running turn or send any native steer RPC.
    assert!(harness.sent().is_empty());
    assert_eq!(harness.transcript().queued.len(), 1);
    assert!(harness.transcript().queued[0].steered);
    assert_eq!(users(&harness), ["investigate the bug"]);

    // Next tool/invocation hook pops the steered prompt cleanly.
    let popped = steer_pop_delivered(&mut harness, Some(SESSION));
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
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());
    harness.respond(first, json!({"stopReason": "end_turn"}));
    assert!(harness.sent().is_empty());
}

#[test]
fn a_delayed_steer_keeps_its_prepared_role_and_the_next_pick_waits() {
    use sheprd_chat_protocol::{Role, RoleBrief};
    let brief = |name: &str| RoleBrief {
        role: Role {
            id: name.to_lowercase(),
            name: name.into(),
            ..Role::default()
        },
        instructions: format!("Act as {name}."),
        ..RoleBrief::default()
    };
    let pick = |h: &mut Harness, role: Option<RoleBrief>| {
        h.command(
            0,
            Command::SetRole {
                role: role.map(Box::new),
            },
        );
    };
    for (prepared, later) in [
        (None, Some(brief("Reviewer"))),
        (Some(brief("Builder")), Some(brief("Reviewer"))),
        (Some(brief("Builder")), None),
    ] {
        let mut h = antigravity_ready();
        let turn = prompt(&mut h, 0, "start");
        let first = h.transcript().last_entry_id().unwrap();
        assert!(steer_pop_delivered(&mut h, Some(SESSION)).is_empty());
        pick(&mut h, prepared.clone());
        let id = typed(&mut h, "delayed");
        h.command(0, Command::SendNow { id });
        pick(&mut h, later.clone());
        let delivered = steer_pop_delivered(&mut h, Some(SESSION));
        assert_eq!(delivered.len(), 1);
        assert_eq!(delivered[0].contains("Act as Builder."), prepared.is_some());
        let delayed = h.transcript().last_entry_id().unwrap();
        let roles = h.transcript().roles.as_ref().unwrap();
        assert_eq!(roles.at(first), None);
        assert_eq!(roles.at(delayed), prepared.as_ref().map(|b| &b.role));
        assert_eq!(roles.current(), later.as_ref().map(|b| &b.role));
        assert!(h.session.picks.role_pending);

        h.respond(turn, json!({"stopReason": "end_turn"}));
        prompt(&mut h, 0, "next");
        let t = h.transcript();
        let roles = t.roles.as_ref().unwrap();
        assert_eq!(
            roles.at(t.last_entry_id().unwrap()),
            later.as_ref().map(|b| &b.role)
        );
        let EntryKind::User {
            note: Some(note), ..
        } = &t.entries.last().unwrap().kind
        else {
            panic!("missing role note");
        };
        assert!(note.contains(if later.is_some() {
            "Act as Reviewer."
        } else {
            "ended your role"
        }));
        assert!(!h.session.picks.role_pending);
    }
}

#[test]
fn a_sharing_note_dropped_with_its_prompt_goes_with_the_next() {
    let mut harness = antigravity_ready();
    let first = prompt(&mut harness, 0, "work");
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());
    let _daemon = harness.subscribe(1, false, None);
    harness.command(
        1,
        Command::SetShared {
            share: Uuid::new_v4(),
            on: true,
            tools: true,
        },
    );

    let id = typed(&mut harness, "never mind");
    harness.command(0, Command::SendNow { id });
    harness.command(0, Command::Cancel);
    harness.respond(first, json!({"stopReason": "cancelled"}));
    harness.command(0, Command::Unqueue { id });
    assert!(harness.transcript().queued.is_empty());

    typed(&mut harness, "go on");
    let next = harness.last_request("session/prompt")["params"]["prompt"].to_string();
    assert!(
        next.contains("go on") && next.contains("shared live"),
        "{next}"
    );
}

#[test]
fn steer_pop_rejects_missing_or_child_session_ids() {
    let mut harness = antigravity_ready();
    prompt(&mut harness, 0, "parent task");

    // Probes without a session id or from a nested child agent must neither
    // enable steering nor steal the parent's prompts.
    assert!(steer_pop_delivered(&mut harness, None).is_empty());
    assert!(steer_pop_delivered(&mut harness, Some("child-session")).is_empty());
    assert!(!harness.transcript().session.as_ref().unwrap().can_steer);

    // Matching session enables steering.
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());
    assert!(harness.transcript().session.as_ref().unwrap().can_steer);

    let id = typed(&mut harness, "parent steer");
    harness.command(0, Command::SendNow { id });

    // Child or anonymous probe still cannot take the parent's pending prompt.
    assert!(steer_pop_delivered(&mut harness, None).is_empty());
    assert!(steer_pop_delivered(&mut harness, Some("child-session")).is_empty());
    assert_eq!(harness.transcript().queued.len(), 1);
    assert!(harness.transcript().queued[0].steered);

    // Only the active session pops it.
    assert_eq!(
        steer_pop_delivered(&mut harness, Some(SESSION)),
        vec!["parent steer".to_owned()]
    );
    assert!(harness.transcript().queued.is_empty());
}

#[test]
fn failed_delivery_releases_lease_and_keeps_prompts_for_retry_or_fallback() {
    let mut harness = antigravity_ready();
    let first = prompt(&mut harness, 0, "work");
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());

    let id = typed(&mut harness, "do not lose me");
    harness.command(0, Command::SendNow { id });

    // Lease the prompt without confirming delivery yet.
    let lease = steer_lease(&mut harness, Some(SESSION));
    assert_eq!(lease.ids, vec![id]);
    assert_eq!(lease.messages, vec!["do not lose me".to_owned()]);
    assert_eq!(harness.transcript().queued.len(), 1);
    assert!(harness.transcript().queued[0].steered);
    assert_eq!(users(&harness), ["work"]);

    // While leased in flight, a second probe does not double-deliver it.
    assert!(steer_lease(&mut harness, Some(SESSION)).ids.is_empty());

    // Delivery fails (e.g., broken pipe or hook timeout): lease is released.
    harness.input(Input::SteerConfirm {
        delivered: false,
        epoch: lease.epoch,
        ids: lease.ids,
    });
    assert_eq!(harness.transcript().queued.len(), 1);
    assert!(harness.transcript().queued[0].steered);

    // If the turn ends without a successful pop, the prompt still goes next.
    harness.respond(first, json!({"stopReason": "end_turn"}));
    let next = harness.last_request("session/prompt");
    assert_eq!(next["params"]["prompt"][0]["text"], "do not lose me");
    assert_eq!(users(&harness), ["work", "do not lose me"]);
}

#[test]
fn steer_pop_batches_within_frame_limit_and_unsteers_oversized_single_prompt() {
    let mut harness = antigravity_ready();
    let first = prompt(&mut harness, 0, "work");
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());

    let a = typed(&mut harness, "first prompt text");
    let b = typed(&mut harness, "second prompt text");
    harness.command(0, Command::SendNow { id: a });
    harness.command(0, Command::SendNow { id: b });

    // Tight budget fits only the first prompt, leaving the second pending.
    let limit = 60;
    let (reply, answer) = bounded(1);
    harness
        .session
        .steer_pop_bounded(Some(SESSION), limit, reply);
    let batch1 = answer.recv().unwrap();
    assert_eq!(batch1.ids, vec![a]);
    assert_eq!(batch1.messages, vec!["first prompt text".to_owned()]);
    let frame1 = encode_frame(&crate::steer_hook::PopReply::new(batch1.messages)).unwrap();
    assert!(frame1.len() - 4 <= limit);
    harness.input(Input::SteerConfirm {
        delivered: true,
        epoch: batch1.epoch,
        ids: batch1.ids,
    });

    // Next pop delivers the remaining prompt.
    let (reply, answer) = bounded(1);
    harness
        .session
        .steer_pop_bounded(Some(SESSION), limit, reply);
    let batch2 = answer.recv().unwrap();
    assert_eq!(batch2.ids, vec![b]);
    assert_eq!(batch2.messages, vec!["second prompt text".to_owned()]);
    harness.input(Input::SteerConfirm {
        delivered: true,
        epoch: batch2.epoch,
        ids: batch2.ids,
    });

    // A single prompt that exceeds the frame cap on its own is unsteered for
    // the next turn instead of blocking or disappearing.
    let huge = typed(&mut harness, &"x".repeat(80));
    let tiny = typed(&mut harness, "tiny");
    harness.command(0, Command::SendNow { id: huge });
    harness.command(0, Command::SendNow { id: tiny });
    let (reply, answer) = bounded(1);
    harness
        .session
        .steer_pop_bounded(Some(SESSION), limit, reply);
    let batch3 = answer.recv().unwrap();
    assert_eq!(batch3.ids, vec![tiny]);
    assert_eq!(batch3.messages, vec!["tiny".to_owned()]);
    harness.input(Input::SteerConfirm {
        delivered: true,
        epoch: batch3.epoch,
        ids: batch3.ids,
    });

    // The oversized prompt stayed queued (unsteered) and runs when the turn ends.
    assert_eq!(harness.transcript().queued.len(), 1);
    assert_eq!(harness.transcript().queued[0].id, huge);
    assert!(!harness.transcript().queued[0].steered);
    harness.respond(first, json!({"stopReason": "end_turn"}));
    let next = harness.last_request("session/prompt");
    assert_eq!(next["params"]["prompt"][0]["text"], "x".repeat(80));
}

#[test]
fn oversized_image_followed_by_supported_image_keeps_each_path_paired() {
    let mut harness = antigravity_ready();
    prompt(&mut harness, 0, "work");
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());

    let dir = tempfile::tempdir().unwrap();
    let huge_img = dir.path().join("huge.png");
    let small_img = dir.path().join("small.png");
    // Exceeds `files::MAX_IMAGE`, so `files::prepare` emits a `ResourceLink`.
    std::fs::write(&huge_img, vec![0u8; crate::files::MAX_IMAGE as usize + 1]).unwrap();
    std::fs::write(&small_img, b"tiny png bytes").unwrap();

    let id = harness.command(
        0,
        Command::Prompt {
            origin: None,
            text: "compare these".to_owned(),
            attachments: vec![
                Attachment {
                    path: huge_img.display().to_string(),
                },
                Attachment {
                    path: small_img.display().to_string(),
                },
            ],
        },
    );
    harness.command(0, Command::SendNow { id });

    let popped = steer_pop_delivered(&mut harness, Some(SESSION));
    assert_eq!(popped.len(), 1);
    let huge_ref = format!("@{}", huge_img.display());
    let small_ref = format!("@{}", small_img.display());
    assert_eq!(popped[0].matches(&huge_ref).count(), 1, "{}", popped[0]);
    assert_eq!(popped[0].matches(&small_ref).count(), 1, "{}", popped[0]);
}

#[test]
fn multiple_hook_steers_pop_in_fifo_order_and_deduplicate_echoes() {
    let mut harness = antigravity_ready();
    prompt(&mut harness, 0, "start");
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());

    let a = typed(&mut harness, "first steer");
    let b = typed(&mut harness, "second steer");
    harness.command(0, Command::SendNow { id: a });
    harness.command(0, Command::SendNow { id: b });

    let popped = steer_pop_delivered(&mut harness, Some(SESSION));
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
                    "sessionId": SESSION,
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
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());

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
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());

    let id = typed(&mut harness, "steer me");
    harness.command(0, Command::SendNow { id });
    assert!(harness.transcript().queued[0].steered);

    // Lease the steer in flight, then Stop before the hook acknowledges.
    let lease = steer_lease(&mut harness, Some(SESSION));
    assert_eq!(lease.ids, vec![id]);

    harness.command(0, Command::Cancel);
    harness.last_request("session/cancel");
    assert!(harness.transcript().queued[0].held);
    assert!(!harness.transcript().queued[0].steered);

    // A late confirmation from the pre-Stop lease must be ignored so the held
    // prompt stays queued and is not falsely marked delivered.
    harness.input(Input::SteerConfirm {
        delivered: true,
        epoch: lease.epoch,
        ids: lease.ids,
    });
    assert_eq!(harness.transcript().queued.len(), 1);
    assert!(harness.transcript().queued[0].held);
    assert_eq!(users(&harness), ["one"]);
    assert!(steer_pop_delivered(&mut harness, Some(SESSION)).is_empty());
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
    assert!(steer_pop_delivered(&mut harness, Some("s1")).is_empty());
    let id = typed(&mut harness, "two");
    harness.command(0, Command::SendNow { id });
    // Still uses native herdr/steer, not hook steering.
    let request = harness.last_request(crate::harness::steer::METHOD);
    assert_eq!(request["params"]["id"], json!(id.0));
    assert!(steer_pop_delivered(&mut harness, Some("s1")).is_empty());
}

#[test]
fn a_hook_cannot_take_a_correction_while_stop_is_pending() {
    let mut h = antigravity_ready();
    let first = prompt(&mut h, 0, "one");
    assert!(steer_pop_delivered(&mut h, Some(SESSION)).is_empty());
    h.command(0, Command::Cancel);
    h.last_request("session/cancel");
    let id = typed(&mut h, "two");
    h.command(0, Command::SendNow { id });
    assert!(steer_pop_delivered(&mut h, Some(SESSION)).is_empty());
    assert!(h.sent().is_empty());
    h.respond(first, json!({"stopReason": "cancelled"}));
    let next = h.last_request("session/prompt");
    let blocks = &next["params"]["prompt"];
    assert!(blocks[0]["text"].as_str().unwrap().contains("withdrawn"));
    assert_eq!(blocks[1]["text"], "two");
}
