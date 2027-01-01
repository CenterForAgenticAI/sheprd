use super::*;

pub(super) fn started(dir: &std::path::Path, load: bool) -> Harness {
    started_with(dir, load, None)
}

fn started_with(dir: &std::path::Path, load: bool, thread: Option<ThreadStart>) -> Harness {
    let mut h = harness_with(Config {
        thread,
        load: load.then(|| "s1".to_owned()),
        require_load: load,
        ..config()
    });
    h.session.keep_history(dir.to_owned());
    h.session.start();
    let id = h.last_request("initialize")["id"].as_i64().unwrap();
    h.respond(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    h
}

#[test]
fn only_a_loaded_session_gets_its_saved_conversation_and_never_double_replays_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = started(dir.path(), false);
    let id = h.last_request("session/new")["id"].as_i64().unwrap();
    h.respond(id, json!({"sessionId":"s1"}));
    let _sub = h.subscribe(7, false, None);
    let turn = prompt(&mut h, 7, "before reboot");
    h.agent_says("saved answer");
    h.respond(turn, json!({"stopReason":"end_turn"}));
    drop(h);

    // A later build must still open the original v1 checkpoint, whose
    // provider, cwd and session identity appeared only in its filename.
    let path = std::fs::read_dir(dir.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut original: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    original.as_object_mut().unwrap().remove("identity");
    std::fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();

    for replay in [false, true] {
        let mut h = started(dir.path(), true);
        assert!(h.transcript().entries.is_empty());
        let load = h.last_request("session/load");
        assert_eq!(load["params"]["sessionId"], "s1");
        if replay {
            h.update(json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"before reboot"}}));
            h.agent_says("saved answer");
        }
        h.respond(load["id"].as_i64().unwrap(), json!({}));
        for text in ["before reboot", "saved answer"] {
            assert_eq!(
                h.transcript()
                    .entries
                    .iter()
                    .filter(|entry| entry.kind.text() == Some(text))
                    .count(),
                1
            );
        }
        assert!(h.transcript().permissions.is_empty());
        assert!(h.transcript().queued.is_empty());
    }
}

#[test]
fn a_checkpoint_without_a_thread_restores_a_confirmed_stop_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = started(dir.path(), false);
    let id = h.last_request("session/new")["id"].as_i64().unwrap();
    h.respond(id, json!({"sessionId":"s1"}));
    let turn = prompt(&mut h, 1, "withdraw this");
    h.command(1, Command::Cancel);
    h.respond(turn, json!({"stopReason":"cancelled"}));
    drop(h);

    for pending in [true, false] {
        let mut h = started(dir.path(), true);
        let load = h.last_request("session/load")["id"].as_i64().unwrap();
        h.respond(load, json!({}));
        let agent = h.agent.clone();
        let (turn, blocks) = threads::sent_prompt(&mut h, &agent, "Commit");
        assert_eq!(blocks[0].contains("cancelled request"), pending);
        h.respond(turn, json!({"stopReason":"end_turn"}));
    }
}

#[test]
fn picker_resume_restores_the_stop_after_message_only_replay_but_a_cleared_thread_wins() {
    use sheprd_chat_protocol::thread::ThreadId;
    let dir = tempfile::tempdir().unwrap();
    let threads_dir = tempfile::tempdir().unwrap();
    let mut h = started(dir.path(), false);
    let id = h.last_request("session/new")["id"].as_i64().unwrap();
    h.respond(id, json!({"sessionId":"s1"}));
    let turn = prompt(&mut h, 1, "wrong task");
    h.agent_says("started");
    h.command(1, Command::Cancel);
    h.respond(turn, json!({"stopReason":"cancelled"}));
    drop(h);

    let id = ThreadId::random();
    let checkpoint = std::fs::read_dir(dir.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let stale = std::fs::read(&checkpoint).unwrap();
    for pending in [true, false] {
        std::fs::write(&checkpoint, &stale).unwrap();
        let mut h = started_with(dir.path(), true, Some(kept::reopen(threads_dir.path(), id)));
        let load = h.last_request("session/load")["id"].as_i64().unwrap();
        h.update(json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"wrong task"}}));
        h.agent_says("started");
        h.respond(load, json!({}));
        let entries = &h.transcript().entries;
        assert_eq!(
            entries
                .iter()
                .filter(|e| matches!(e.kind, EntryKind::User { .. }))
                .count(),
            1
        );
        assert_eq!(
            entries
                .iter()
                .filter(|e| matches!(e.kind, EntryKind::Agent { .. }))
                .count(),
            1
        );
        assert_eq!(entries.iter().any(|e| matches!(&e.kind, EntryKind::Turn(summary) if summary.end == sheprd_chat_protocol::TurnEnd::Cancelled)), pending);
        let agent = h.agent.clone();
        let (turn, blocks) = threads::sent_prompt(&mut h, &agent, "Commit");
        assert_eq!(blocks[0].contains("cancelled request"), pending);
        h.respond(turn, json!({"stopReason":"end_turn"}));
    }
}
