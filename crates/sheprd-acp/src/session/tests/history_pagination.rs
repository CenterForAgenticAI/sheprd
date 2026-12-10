use super::*;
use sheprd_chat_protocol::{
    EntryId, Guest, ToolContent,
    thread::{ThreadId, file},
};

fn kept_ready(dir: &std::path::Path, id: ThreadId) -> Harness {
    let mut cfg = config();
    cfg.cwd = kept::work();
    cfg.harness = Some(Agent::Claude);
    cfg.thread = Some(ThreadStart::read(dir.to_owned(), id).unwrap());
    let mut harness = harness_with(cfg);
    harness.session.start();
    let init = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(init, json!({"protocolVersion": 1}));
    let open = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(open, json!({"sessionId": "s1"}));
    harness
}

fn load_page(
    harness: &mut Harness,
    conn: ConnId,
    receiver: &Receiver<ServerMessage>,
    before: EntryId,
    limit: u32,
) -> (Vec<sheprd_chat_protocol::Entry>, bool, bool) {
    let id = CommandId::random();
    harness.session.handle(Input::Command {
        command: Command::LoadHistory { before, limit },
        conn,
        id,
    });
    let messages = drain(receiver);
    let page = messages.iter().find_map(|msg| match msg {
        ServerMessage::History {
            id: got,
            entries,
            has_more,
            trimmed,
        } if *got == id => Some((entries.clone(), *has_more, *trimmed)),
        _ => None,
    });
    let acked = messages
        .iter()
        .any(|msg| matches!(msg, ServerMessage::Ack { id: got, rejected: None } if *got == id));
    assert!(acked, "LoadHistory should acknowledge: {messages:?}");
    page.expect("LoadHistory should return a History page")
}

#[test]
fn load_history_pages_back_truncated_entries_unclipped_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();
    let mut harness = kept_ready(dir.path(), thread);
    let client = harness.subscribe(1, false, None);
    let _ = drain(&client);

    // Push a first prompt and enough large diffs to force live truncation past
    // MAX_TRANSCRIPT_TEXT while keeping every entry whole in the thread file.
    let first = prompt(&mut harness, 0, "first prompt");
    for index in 0..24 {
        let call = format!("d{index}");
        let big = "x".repeat(128 * 1024);
        harness.update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": call,
            "title": format!("Edit file {index}"),
            "kind": "edit",
            "status": "completed",
            "content": [{"type": "diff", "path": format!("f{index}.rs"), "oldText": big, "newText": big}]
        }));
    }
    harness.respond(first, json!({"stopReason": "end_turn"}));
    let _ = drain(&client);

    let transcript = harness.transcript();
    assert!(transcript.truncated);
    let first_live = transcript.entries[0].id;
    assert!(
        !matches!(transcript.entries[0].kind, EntryKind::User { .. }),
        "live transcript should have evicted the first prompt"
    );

    // Page backwards in chunks of 4 until we reach the beginning.
    let mut before = first_live;
    let mut collected = Vec::new();
    loop {
        let (page, has_more, trimmed) = load_page(&mut harness, ConnId(1), &client, before, 4);
        assert!(!trimmed);
        assert!(!page.is_empty());
        assert!(page.windows(2).all(|w| w[0].id < w[1].id));
        assert!(page.last().unwrap().id < before);
        before = page[0].id;
        let mut combined = page;
        combined.append(&mut collected);
        collected = combined;
        if !has_more {
            break;
        }
    }

    assert!(
        matches!(&collected[0].kind, EntryKind::User { text, .. } if text == "first prompt"),
        "paging should reach the very first prompt"
    );
    let has_full_diff = collected.iter().any(|entry| match &entry.kind {
        EntryKind::Tool(tool) => tool.content.iter().any(
            |content| matches!(content, ToolContent::Diff { new, .. } if new.len() == 128 * 1024),
        ),
        _ => false,
    });
    assert!(has_full_diff, "disk pages retain full diffs");
}

#[test]
fn load_history_after_thread_reopen_skips_recovered_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();

    // First run: write two turns and shut down.
    {
        let mut harness = kept_ready(dir.path(), thread);
        let id = prompt(&mut harness, 0, "turn one");
        harness.update(json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "answer one"}
        }));
        harness.respond(id, json!({"stopReason": "end_turn"}));
        let id = prompt(&mut harness, 0, "turn two");
        harness.update(json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "answer two"}
        }));
        harness.respond(id, json!({"stopReason": "end_turn"}));
        harness.session.handle(Input::Shutdown);
    }

    // Reopen the same thread with only turn two in the preloaded history,
    // mimicking a truncated log / checkpoint restore.
    let mut history = Transcript::new("Claude");
    history.entries = vec![
        sheprd_chat_protocol::Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                files: 0,
                guest: None,
                note: None,
                text: "turn two".to_owned(),
            },
        },
        sheprd_chat_protocol::Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "answer two".to_owned(),
            },
        },
    ];
    let mut cfg = config();
    cfg.cwd = kept::work();
    cfg.harness = Some(Agent::Claude);
    cfg.load = Some("s1".to_owned());
    cfg.history = Some(history);
    cfg.thread = Some(ThreadStart::read(dir.path().to_owned(), thread).unwrap());
    let mut harness = harness_with(cfg);
    harness.session.start();
    let init = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(
        init,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let load = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(load, json!({}));

    assert!(harness.transcript().truncated);
    let client = harness.subscribe(1, false, None);
    let _ = drain(&client);
    let first_live = harness.transcript().entries[0].id;

    let (page, has_more, trimmed) = load_page(&mut harness, ConnId(1), &client, first_live, 50);
    assert!(!has_more);
    assert!(!trimmed);
    assert!(page.iter().all(|entry| entry.id < first_live));
    let texts: Vec<_> = page.iter().filter_map(|entry| entry.kind.text()).collect();
    assert_eq!(texts, vec!["turn one", "answer one"]);
}

#[test]
fn unkept_session_and_guest_connection_handle_load_history_cleanly() {
    let mut harness = ready();
    let client = harness.subscribe(1, false, None);
    let _ = drain(&client);

    let (entries, has_more, trimmed) = load_page(&mut harness, ConnId(1), &client, EntryId(1), 20);
    assert!(entries.is_empty());
    assert!(!has_more);
    assert!(!trimmed);

    // A guest connection cannot read history.
    let guest_conn = ConnId(2);
    let guest_rx = harness.subscribe(2, false, None);
    let _ = drain(&guest_rx);
    let guest_id = CommandId::random();
    harness.session.handle(Input::Command {
        command: Command::GuestPrompt {
            guest: Guest::new("Alice", "cli"),
            text: "hi".to_owned(),
        },
        conn: guest_conn,
        id: guest_id,
    });
    let _ = drain(&guest_rx);
    let load_id = CommandId::random();
    harness.session.handle(Input::Command {
        command: Command::LoadHistory {
            before: EntryId(1),
            limit: 10,
        },
        conn: guest_conn,
        id: load_id,
    });
    let replies = drain(&guest_rx);
    assert!(replies.iter().any(|msg| matches!(
        msg,
        ServerMessage::Ack {
            id,
            rejected: Some(Rejection::GuestOnly)
        } if *id == load_id
    )));
    assert!(
        !replies
            .iter()
            .any(|msg| matches!(msg, ServerMessage::History { .. }))
    );
}

#[test]
fn disk_trimmed_thread_reports_trimmed_when_reaching_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();

    // Write two turns and shut down so the thread record & transcript exist.
    {
        let mut harness = kept_ready(dir.path(), thread);
        let id = prompt(&mut harness, 0, "first prompt");
        harness.agent_says("reply one");
        harness.respond(id, json!({"stopReason": "end_turn"}));
        let id = prompt(&mut harness, 0, "second prompt");
        harness.agent_says("reply two");
        harness.respond(id, json!({"stopReason": "end_turn"}));
        harness.session.handle(Input::Shutdown);
    }

    // Mark the middle entries (reply one) as trimmed on disk, keeping first prompt
    // and second turn as `file::Writer::rewrite` does past `MAX_FILE`.
    let path = sheprd_chat_protocol::thread::transcript_path(dir.path(), &thread);
    let before_trim = file::Contents::read(&path).unwrap();
    let reply_one_id = before_trim
        .entries
        .iter()
        .find(|entry| entry.kind.text() == Some("reply one"))
        .unwrap()
        .id;
    let mut raw = std::fs::read_to_string(&path).unwrap();
    raw.push_str(&format!(
        "{{\"line\":\"trimmed\",\"from\":{},\"to\":{}}}\n",
        reply_one_id.0, reply_one_id.0
    ));
    std::fs::write(&path, raw).unwrap();

    // Reopen with only the second turn in memory and page backwards.
    let mut history = Transcript::new("Claude");
    history.entries = vec![
        sheprd_chat_protocol::Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                files: 0,
                guest: None,
                note: None,
                text: "second prompt".to_owned(),
            },
        },
        sheprd_chat_protocol::Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "reply two".to_owned(),
            },
        },
    ];
    let mut cfg = config();
    cfg.cwd = kept::work();
    cfg.harness = Some(Agent::Claude);
    cfg.load = Some("s1".to_owned());
    cfg.history = Some(history);
    cfg.thread = Some(ThreadStart::read(dir.path().to_owned(), thread).unwrap());
    let mut harness = harness_with(cfg);
    harness.session.start();
    let init = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(
        init,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let load = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(load, json!({}));

    let client = harness.subscribe(1, false, None);
    let _ = drain(&client);
    let first_live = harness.transcript().entries[0].id;
    let (page, has_more, trimmed) = load_page(&mut harness, ConnId(1), &client, first_live, 50);
    assert!(!has_more);
    assert!(trimmed);
    assert!(
        page.iter()
            .any(|entry| entry.kind.text() == Some("first prompt")),
        "pinned first prompt should still be returned"
    );
    assert!(
        !page
            .iter()
            .any(|entry| entry.kind.text() == Some("reply one")),
        "trimmed entry should not be returned"
    );
}

#[test]
fn load_history_returns_reopened_entries_after_live_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();

    // First run: save two turns on disk and shut down.
    {
        let mut harness = kept_ready(dir.path(), thread);
        let id = prompt(&mut harness, 0, "turn one");
        harness.agent_says("answer one");
        harness.respond(id, json!({"stopReason": "end_turn"}));
        let id = prompt(&mut harness, 0, "turn two");
        harness.agent_says("answer two");
        harness.respond(id, json!({"stopReason": "end_turn"}));
        harness.session.handle(Input::Shutdown);
    }

    // Reopen the thread with turn two recovered into the live window.
    let mut history = Transcript::new("Claude");
    history.entries = vec![
        sheprd_chat_protocol::Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                files: 0,
                guest: None,
                note: None,
                text: "turn two".to_owned(),
            },
        },
        sheprd_chat_protocol::Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "answer two".to_owned(),
            },
        },
    ];
    let mut cfg = config();
    cfg.cwd = kept::work();
    cfg.harness = Some(Agent::Claude);
    cfg.load = Some("s1".to_owned());
    cfg.history = Some(history);
    cfg.thread = Some(ThreadStart::read(dir.path().to_owned(), thread).unwrap());
    let mut harness = harness_with(cfg);
    harness.session.start();
    let init = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(
        init,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let load = harness.sent()[0]["id"].as_i64().unwrap();
    harness.respond(load, json!({}));

    let client = harness.subscribe(1, false, None);
    let _ = drain(&client);

    // Push large diffs in turn three so Change::Truncate drops the recovered
    // turn-two entries out of the live window.
    let id = prompt(&mut harness, 0, "turn three");
    for index in 0..24 {
        let call = format!("d{index}");
        let big = "y".repeat(128 * 1024);
        harness.update(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": call,
            "title": format!("Edit {index}"),
            "kind": "edit",
            "status": "completed",
            "content": [{"type": "diff", "path": format!("g{index}.rs"), "oldText": big, "newText": big}]
        }));
    }
    harness.respond(id, json!({"stopReason": "end_turn"}));
    let _ = drain(&client);

    assert!(
        !harness
            .transcript()
            .entries
            .iter()
            .any(|e| e.kind.text() == Some("turn two")),
        "recovered turn two should have been truncated out of the live window"
    );

    // Paging backwards must recover turn two AND turn one without gaps or duplicates.
    let mut before = harness.transcript().entries[0].id;
    let mut collected = Vec::new();
    loop {
        let (page, has_more, trimmed) = load_page(&mut harness, ConnId(1), &client, before, 10);
        assert!(!trimmed);
        assert!(!page.is_empty());
        assert!(page.windows(2).all(|w| w[0].id < w[1].id));
        assert!(page.last().unwrap().id < before);
        before = page[0].id;
        let mut combined = page;
        combined.append(&mut collected);
        collected = combined;
        if !has_more {
            break;
        }
    }

    let texts: Vec<_> = collected
        .iter()
        .filter_map(|entry| entry.kind.text())
        .collect();
    assert_eq!(
        texts,
        vec![
            "turn one",
            "answer one",
            "turn two",
            "answer two",
            "Continued from Claude's earlier session",
            "turn three"
        ]
    );
}

fn load_outline(
    harness: &mut Harness,
    receiver: &Receiver<ServerMessage>,
    before: EntryId,
) -> Vec<sheprd_chat_protocol::OutlineTurn> {
    let id = CommandId::random();
    harness.session.handle(Input::Command {
        command: Command::LoadOutline { before },
        conn: ConnId(1),
        id,
    });
    let messages = drain(receiver);
    assert!(
        messages
            .iter()
            .any(|msg| matches!(msg, ServerMessage::Ack { id: got, rejected: None } if *got == id)),
        "LoadOutline should acknowledge: {messages:?}"
    );
    messages
        .into_iter()
        .find_map(|msg| match msg {
            ServerMessage::Outline {
                id: got,
                turns,
                gap: None,
            } if got == id => Some(turns),
            _ => None,
        })
        .expect("LoadOutline should return an Outline")
}

#[test]
fn load_outline_names_every_prompt_the_live_window_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = kept_ready(dir.path(), ThreadId::random());
    let client = harness.subscribe(1, false, None);
    for turn in 0..6 {
        let id = prompt(&mut harness, 0, &format!("prompt {turn}"));
        harness.update(json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": format!("answer {turn}")}
        }));
        for index in 0..5 {
            let big = "x".repeat(128 * 1024);
            harness.update(json!({
                "sessionUpdate": "tool_call",
                "toolCallId": format!("d{turn}-{index}"),
                "title": "Edit",
                "kind": "edit",
                "status": "completed",
                "content": [{"type": "diff", "path": "f.rs", "oldText": big, "newText": big}]
            }));
        }
        harness.respond(id, json!({"stopReason": "end_turn"}));
        // A client that falls too far behind is dropped.
        let _ = drain(&client);
    }
    let transcript = harness.transcript();
    assert!(transcript.truncated);
    let live = transcript
        .entries
        .iter()
        .filter(|entry| matches!(entry.kind, EntryKind::User { .. }))
        .count();
    assert!(live < 6, "the live window should have dropped prompts");
    let first_live = transcript.entries[0].id;

    let turns = load_outline(&mut harness, &client, first_live);
    assert_eq!(turns.len() + live, 6, "every prompt is named once");
    for (at, turn) in turns.iter().enumerate() {
        assert_eq!(turn.label, format!("prompt {at}"));
        assert_eq!(turn.summary, format!("answer {at}"));
    }

    // Each is an entry that paging back brings.
    let (page, ..) = load_page(
        &mut harness,
        ConnId(1),
        &client,
        EntryId(turns[0].id.0 + 1),
        1,
    );
    assert_eq!(page[0].id, turns[0].id);
}

#[test]
fn an_unkept_session_has_an_empty_outline() {
    let mut harness = ready();
    let client = harness.subscribe(1, false, None);
    let _ = drain(&client);
    assert!(load_outline(&mut harness, &client, EntryId(9)).is_empty());
}
