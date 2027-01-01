use super::*;
use sheprd_chat_protocol::thread::continuation::excerpt::{self, Boundary};

#[test]
fn a_restored_attachment_never_becomes_a_later_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut first = kept(dir.path(), id, None);
    let turn = prompt(&mut first, 1, "inspect");
    first.agent_says("later reply");
    first.respond(turn, json!({"stopReason":"end_turn"}));
    drop(first);
    let mut saved = contents(dir.path(), &id)
        .entries
        .into_iter()
        .find(|e| matches!(e.kind, EntryKind::User { .. }))
        .unwrap();
    if let EntryKind::User { text, files, .. } = &mut saved.kind {
        text.push_str("\n📎 notes.txt");
        *files = 1;
    }
    let mut writer = thread::file::Writer::open(dir.path(), &id).unwrap();
    writer.append(&[&saved]).unwrap();
    let mut history = Transcript::new("Claude");
    history.entries = vec![user_entry(1, "inspect\nprivate attachment")];
    let resumed = kept_with(dir.path(), id, Some("s1"), Some(history.clone()));
    let t = resumed.transcript();
    let display = t
        .entries
        .iter()
        .find(|e| matches!(e.kind, EntryKind::User { .. }))
        .unwrap()
        .id;
    let through = excerpt::saved_id(t.session.as_ref().unwrap(), display);
    let load = |at| excerpt::load(dir.path(), id, at, Boundary::Prompt, str::to_owned);
    assert!(matches!(load(through), Err(excerpt::Error::Unverified)));
    assert_eq!(load(saved.id).unwrap().text, "User · inspect\n\n");
    drop(resumed);
    let again = kept_with(dir.path(), id, Some("s1"), Some(history));
    let session = again.transcript().session.as_ref().unwrap();
    assert!(session.restored_entries.contains_key(&through));
    assert!(matches!(load(through), Err(excerpt::Error::Unverified)));
}

#[test]
fn the_first_fork_quote_cannot_be_lost_to_an_agent_switch() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = kept(dir.path(), ThreadId::random(), None);
    h.session.thread.restore_handoff("quoted context".into());
    h.session.thread.prompted("/help", None, None, false);
    assert_eq!(
        h.session.set_agent(Agent::Codex),
        Err(Rejection::AgentFixed)
    );
    assert_eq!(
        h.session.thread.take_handoff().as_deref(),
        Some("quoted context")
    );
}

#[test]
fn load_replay_preserves_repeated_prompts_and_rejects_unmatched_chunks() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    repeated_prompt_history(dir.path(), id);
    let (mut h, load) = loading(dir.path(), id);
    for (words, answer) in [
        ("again", "first answer"),
        ("again", "later answer"),
        ("private payload", "end"),
    ] {
        h.update(
            json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":words}}),
        );
        h.agent_says(answer);
    }
    h.respond(load, json!({}));
    let t = h.transcript();
    let mut prompts = t
        .entries
        .iter()
        .filter(|e| matches!(e.kind, EntryKind::User { .. }))
        .map(|e| {
            let through = excerpt::saved_id(t.session.as_ref().unwrap(), e.id);
            excerpt::load(dir.path(), id, through, Boundary::Prompt, str::to_owned)
        });
    assert_eq!(prompts.next().unwrap().unwrap().text, "User · again\n\n");
    assert_eq!(
        prompts.next().unwrap().unwrap().text,
        "User · again\n\nAgent · first answer\n\nUser · again\n\n"
    );
    assert!(matches!(
        prompts.next(),
        Some(Err(excerpt::Error::Unverified))
    ));
}

fn repeated_prompt_history(dir: &std::path::Path, id: ThreadId) {
    let mut first = kept(dir, id, None);
    for (index, answer) in [(1, "first answer"), (2, "later answer")] {
        let turn = prompt(&mut first, index, "again");
        first.agent_says(answer);
        first.respond(turn, json!({"stopReason":"end_turn"}));
    }
}

fn restored_fork(
    dir: &std::path::Path,
    id: ThreadId,
    history: Transcript,
) -> Result<String, excerpt::Error> {
    let resumed = kept_with(dir, id, Some("s1"), Some(history));
    let t = resumed.transcript();
    let session = t.session.as_ref().unwrap();
    let through = excerpt::saved_id(session, t.entries[0].id);
    excerpt::load(dir, id, through, Boundary::Prompt, str::to_owned).map(|context| context.text)
}

#[test]
fn a_bounded_history_forks_the_repeated_prompt_that_its_reply_identifies() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    repeated_prompt_history(dir.path(), id);
    let mut history = Transcript::new("Claude");
    history.truncated = true;
    history.entries = vec![
        user_entry(1, "again"),
        sheprd_chat_protocol::Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "later answer".into(),
            },
        },
    ];
    assert_eq!(
        restored_fork(dir.path(), id, history).unwrap(),
        "User · again\n\nAgent · first answer\n\nUser · again\n\n"
    );
}

#[test]
fn a_lone_repeated_prompt_stays_unverified_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    repeated_prompt_history(dir.path(), id);
    let mut history = Transcript::new("Claude");
    history.entries = vec![user_entry(1, "again")];
    for _ in 0..2 {
        assert!(matches!(
            restored_fork(dir.path(), id, history.clone()),
            Err(excerpt::Error::Unverified)
        ));
    }
}

#[test]
fn the_preceding_prompt_can_identify_a_repeated_prompt_without_a_reply() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut first = kept(dir.path(), id, None);
    for (index, text) in [(1, "again"), (2, "change scope"), (3, "again")] {
        let turn = prompt(&mut first, index, text);
        first.respond(turn, json!({"stopReason":"end_turn"}));
    }
    drop(first);
    let mut history = Transcript::new("Claude");
    history.entries = vec![user_entry(1, "change scope"), user_entry(2, "again")];
    let resumed = kept_with(dir.path(), id, Some("s1"), Some(history));
    let t = resumed.transcript();
    let through = excerpt::saved_id(t.session.as_ref().unwrap(), t.entries[1].id);
    let fork = excerpt::load(dir.path(), id, through, Boundary::Prompt, str::to_owned).unwrap();
    assert_eq!(
        fork.text,
        "User · again\n\nUser · change scope\n\nUser · again\n\n"
    );
}

fn loading(dir: &std::path::Path, id: ThreadId) -> (Harness, i64) {
    let mut h = harness_with(Config {
        cwd: work(),
        load: Some("s1".into()),
        thread: Some(reopen(dir, id)),
        ..config()
    });
    h.session.start();
    let init = h.last_request("initialize")["id"].as_i64().unwrap();
    h.respond(
        init,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let load = h.last_request("session/load")["id"].as_i64().unwrap();
    (h, load)
}

#[test]
fn replay_matches_a_repeated_prompt_across_the_batch_limit() {
    for padding in [62, 63] {
        let dir = tempfile::tempdir().unwrap();
        let id = ThreadId::random();
        repeated_prompt_history(dir.path(), id);
        let (mut h, load) = loading(dir.path(), id);
        // The prompt or its first reply chunk used to trigger a premature write.
        let tool = |i| {
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("call-{i}"),
            "title": "tool", "kind": "execute", "status": "completed"})
        };
        for i in 0..padding {
            h.update(tool(i));
        }
        h.update(
            json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"again"}}),
        );
        let display = h.transcript().entries.last().unwrap().id;
        if padding == 63 {
            // Tools still reach disk before the replay has completed.
            h.update(tool(63));
            let saved = contents(dir.path(), &id);
            assert!(
                saved
                    .entries
                    .iter()
                    .any(|e| matches!(&e.kind, EntryKind::Tool(t) if t.call_id == "call-63"))
            );
            assert!(!saved.entries.iter().any(|e| e.id == display));
        }
        h.agent_says("later ");
        // A mandatory pre-clip write must not commit the partial reply either.
        h.session.keep_before_clip(display);
        h.agent_says("answer");
        h.respond(load, json!({}));
        let session = h.transcript().session.as_ref().unwrap();
        let through = excerpt::saved_id(session, display);
        let fork = excerpt::load(dir.path(), id, through, Boundary::Prompt, str::to_owned).unwrap();
        assert_eq!(
            fork.text,
            "User · again\n\nAgent · first answer\n\nUser · again\n\n"
        );
        let saved = contents(dir.path(), &id);
        assert_eq!(
            saved
                .entries
                .iter()
                .filter(|e| matches!(e.kind, EntryKind::User { .. }))
                .count(),
            2
        );
    }
}

#[test]
fn history_and_outline_wait_for_the_reply_that_identifies_a_replayed_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    repeated_prompt_history(dir.path(), id);
    let (mut h, load) = loading(dir.path(), id);
    h.update(
        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"again"}}),
    );
    let before = h.transcript().entries.last().unwrap().id;
    let client = h.subscribe(1, false, None);
    let _ = drain(&client);
    let page = CommandId::random();
    let outline = CommandId::random();
    for (id, command) in [
        (page, Command::LoadHistory { before, limit: 50 }),
        (outline, Command::LoadOutline { before }),
    ] {
        h.input(Input::Command {
            conn: ConnId(1),
            id,
            command,
        });
    }
    let early = drain(&client);
    assert!(early.is_empty(), "premature history: {early:?}");
    h.agent_says("later answer");
    h.respond(load, json!({}));
    let messages = drain(&client);
    for request in [page, outline] {
        assert!(messages.iter().any(|m| matches!(m,
            ServerMessage::Ack { id, rejected: None } if *id == request)));
    }
    let entries = messages
        .iter()
        .find_map(|m| match m {
            ServerMessage::History { id, entries, .. } if *id == page => Some(entries),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        entries
            .iter()
            .filter_map(|e| e.kind.text())
            .collect::<Vec<_>>(),
        ["again", "first answer"]
    );
    assert!(messages.iter().any(|m| matches!(m,
        ServerMessage::Outline { id, turns, .. } if *id == outline && turns.len() == 1)));
}

#[test]
fn replay_answers_reconnect_immediately_and_rejects_pending_reads_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    repeated_prompt_history(dir.path(), id);
    let (mut h, _) = loading(dir.path(), id);
    let client = h.subscribe(1, false, None);
    let _ = drain(&client);
    let barrier = CommandId::random();
    let pending = CommandId::random();
    for (id, before) in [(pending, EntryId(7)), (barrier, EntryId(0))] {
        h.input(Input::Command {
            conn: ConnId(1),
            id,
            command: Command::LoadOutline { before },
        });
    }
    assert!(matches!(drain(&client).as_slice(), [
        ServerMessage::Outline { id, turns, .. },
        ServerMessage::Ack { id: ack, rejected: None }
    ] if *id == barrier && *ack == barrier && turns.is_empty()));
    h.session.fail("load failed");
    assert!(drain(&client).iter().any(|m| matches!(m,
        ServerMessage::Ack { id, rejected: Some(Rejection::NotReady) } if *id == pending)));
}
