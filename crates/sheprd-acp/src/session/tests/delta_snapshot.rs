use super::*;

fn apply_all(messages: Vec<ServerMessage>, transcript: &mut Transcript) -> Option<Cursor> {
    let mut last = None;
    for message in messages {
        match message {
            ServerMessage::Snapshot {
                cursor,
                transcript: snapshot,
            } => {
                *transcript = *snapshot;
                last = Some(cursor);
            }
            ServerMessage::DeltaSnapshot(delta) => {
                if let Some(previous) = last {
                    assert_eq!(delta.cursor.epoch, previous.epoch);
                    assert_eq!(delta.base_seq, previous.seq);
                }
                transcript.apply_delta(&delta, false).unwrap();
                last = Some(delta.cursor);
            }
            ServerMessage::Change { change, cursor } => {
                if let Some(previous) = last {
                    assert_eq!(cursor.seq, previous.seq + 1);
                }
                transcript.apply(&change).unwrap();
                last = Some(cursor);
            }
            _ => {}
        }
    }
    last
}

#[test]
fn short_replay_with_a_split_interaction_is_history_but_new_chunks_are_live() {
    let mut harness = ready();
    prompt(&mut harness, 0, "steps");
    harness.agent_says(":::run");
    let client = harness.subscribe_with_delta(1, false, None, true);
    let mut mirror = Transcript::default();
    let cursor = apply_all(drain(&client), &mut mirror).unwrap();
    harness.input(Input::Detach(ConnId(1)));
    harness.agent_says("book Rotate\n- [ ] you: rotate\n:::\n");
    assert!(harness.session.seq - cursor.seq < CATCH_UP);

    let client = harness.subscribe_with_delta(2, false, Some(cursor), true);
    let messages = drain(&client);
    assert!(matches!(&messages[1], ServerMessage::DeltaSnapshot(_)));
    apply_all(messages, &mut mirror);
    assert_eq!(&mirror, harness.transcript());

    harness.agent_says(":::modal Next\n:::");
    assert!(matches!(&drain(&client)[0], ServerMessage::Change { .. }));
}

#[test]
fn large_seq_gap_sends_delta_snapshot_with_only_changed_entries() {
    let mut harness = ready();
    let id = prompt(&mut harness, 0, "early prompt");
    harness.agent_says("early untouched answer");
    harness.respond(id, json!({"stopReason": "end_turn"}));

    let client = harness.subscribe_with_delta(1, false, None, true);
    let mut mirror = Transcript::default();
    let cursor = apply_all(drain(&client), &mut mirror).unwrap();
    let early_ids: Vec<_> = mirror.entries.iter().map(|entry| entry.id).collect();
    assert!(early_ids.len() >= 2);
    harness.input(Input::Detach(ConnId(1)));

    // Stream far more than CATCH_UP chunks while disconnected.
    let turn2 = prompt(&mut harness, 0, "busy turn");
    for _ in 0..=CATCH_UP + 120 {
        harness.agent_says("x");
    }
    harness.respond(turn2, json!({"stopReason": "end_turn"}));
    assert!(harness.session.seq - cursor.seq > CATCH_UP);

    let client = harness.subscribe_with_delta(2, false, Some(cursor), true);
    let messages = drain(&client);
    let ServerMessage::DeltaSnapshot(delta) = &messages[1] else {
        panic!("expected DeltaSnapshot, got {:?}", messages[1]);
    };
    assert_eq!(delta.base_seq, cursor.seq);
    assert_eq!(delta.truncated_before, None);
    // Earlier untouched entries must NOT be resent in the delta.
    for old_id in &early_ids {
        assert!(
            !delta.entries.iter().any(|entry| entry.id == *old_id),
            "untouched entry {old_id:?} should not be resent"
        );
    }
    assert!(!delta.entries.is_empty());

    let after = apply_all(messages, &mut mirror).unwrap();
    assert_eq!(after.seq, harness.session.seq);
    assert_eq!(&mirror, harness.transcript());
}

#[test]
fn delta_snapshot_handles_truncation_replacement_and_metadata() {
    let mut harness = ready();
    let client = harness.subscribe_with_delta(1, false, None, true);
    let mut mirror = Transcript::default();
    let cursor = apply_all(drain(&client), &mut mirror).unwrap();
    harness.input(Input::Detach(ConnId(1)));

    // Push enough large entries to force truncation and push past CATCH_UP.
    let big = "a".repeat(250_000);
    for i in 0..12 {
        let id = prompt(&mut harness, 0, &format!("prompt-{i}"));
        harness.agent_says(&big);
        harness.respond(id, json!({"stopReason": "end_turn"}));
    }
    for _ in 0..=CATCH_UP {
        harness.agent_says("z");
    }
    assert!(harness.transcript().truncated);
    assert!(harness.session.seq - cursor.seq > CATCH_UP);

    let client = harness.subscribe_with_delta(2, false, Some(cursor), true);
    let messages = drain(&client);
    let ServerMessage::DeltaSnapshot(delta) = &messages[1] else {
        panic!("expected DeltaSnapshot, got {:?}", messages[1]);
    };
    assert!(
        delta.truncated_before.is_some(),
        "expected truncated_before to be set"
    );
    apply_all(messages, &mut mirror);
    assert_eq!(&mirror, harness.transcript());
}

#[test]
fn caught_up_client_resumes_with_no_snapshot_or_delta() {
    let mut harness = ready();
    let client = harness.subscribe_with_delta(1, true, None, true);
    let mut mirror = Transcript::default();
    let cursor = apply_all(drain(&client), &mut mirror).unwrap();
    harness.input(Input::Detach(ConnId(1)));

    let client = harness.subscribe_with_delta(2, true, Some(cursor), true);
    let messages = drain(&client);
    assert_eq!(
        messages.len(),
        1,
        "local client already at tip gets only Welcome"
    );
    assert!(matches!(messages[0], ServerMessage::Welcome { .. }));
}

#[test]
fn new_epoch_clears_entry_seqs_and_sends_full_snapshot() {
    let mut cfg = config();
    cfg.choices = Some(vec![Agent::Claude, Agent::Codex]);
    let mut harness = harness_with(cfg);
    harness.session.start();
    let init = harness.last_request("initialize");
    harness.respond(
        init["id"].as_i64().unwrap(),
        json!({"protocolVersion": 1, "agentCapabilities": {}}),
    );
    let new = harness.last_request("session/new");
    harness.respond(new["id"].as_i64().unwrap(), json!({"sessionId": "s1"}));

    let client = harness.subscribe_with_delta(1, false, None, true);
    let mut mirror = Transcript::default();
    let old_cursor = apply_all(drain(&client), &mut mirror).unwrap();
    harness.input(Input::Detach(ConnId(1)));

    // Switch agents -> starts a new epoch.
    harness.command(
        0,
        Command::SetAgent {
            agent: Agent::Codex,
        },
    );
    assert_ne!(harness.session.epoch, old_cursor.epoch);

    let client = harness.subscribe_with_delta(2, false, Some(old_cursor), true);
    let messages = drain(&client);
    assert!(
        matches!(messages[1], ServerMessage::Snapshot { .. }),
        "different epoch must send a full Snapshot, got {:?}",
        messages[1]
    );
}
