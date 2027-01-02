use super::*;

fn indexed() -> (tempfile::TempDir, Store) {
    let home = tempfile::tempdir().unwrap();
    write(&claude_file(home.path()), fixtures::CLAUDE);
    let mut store = Store::in_memory().unwrap();
    index(&mut store, &host(), &roots(home.path()), &redactor(), NOW).unwrap();
    (home, store)
}

#[test]
fn sessions_under_a_folder_are_read_from_the_whole_index() {
    let (_home, store) = indexed();
    let id = host().id;
    let under = |folders: &[&str]| -> Vec<String> {
        store
            .sessions_under(&id, folders, 10)
            .unwrap()
            .into_iter()
            .map(|session| session.native_id)
            .collect()
    };
    assert_eq!(under(&["/home/me/code/app"]), ["0b5c7d1e"]);
    assert_eq!(under(&["/elsewhere", "/home/me/code"]), ["0b5c7d1e"]);
    assert_eq!(under(&["/home/me/code/app/"]), ["0b5c7d1e"]);
    // A folder whose name only starts the same is another folder.
    assert!(under(&["/home/me/code/ap"]).is_empty());
    assert!(under(&["/home/me/code/a%"]).is_empty());
    assert!(under(&[]).is_empty());
    assert!(
        store
            .sessions_under("another-host", &["/home/me/code/app"], 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_session_is_found_by_its_agents_own_id() {
    let (_home, store) = indexed();
    let id = host().id;
    // What the app reads the local host by.
    assert_eq!(store.local_host_id().unwrap(), Some(id.clone()));
    let found = store.sessions_named(&id, "0b5c7d1e").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cwd.as_deref(), Some("/home/me/code/app"));
    assert!(store.sessions_named(&id, "missing").unwrap().is_empty());
    assert!(
        store
            .sessions_named("another-host", "0b5c7d1e")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn windows_folders_match_with_either_separator() {
    let store = Store::in_memory().unwrap();
    let db = &store.connection;
    db.execute(
        "INSERT INTO hosts(host_id,label,os,kind) VALUES ('pc','pc','windows','local')",
        [],
    )
    .unwrap();
    for (id, cwd) in [
        ("root", r"C:\code\app"),
        ("child", r"C:\code\app\src"),
        ("forward", "C:/code/app/docs"),
        ("sibling", r"C:\code\application"),
    ] {
        db.execute(
            "INSERT INTO sessions(session_id,host_id,native_id,user,agent,cwd)
             VALUES (?1,'pc',?1,'me','claude',?2)",
            [id, cwd],
        )
        .unwrap();
    }
    let under = |folder: &str| -> Vec<String> {
        let mut ids: Vec<String> = store
            .sessions_under("pc", &[folder], 10)
            .unwrap()
            .into_iter()
            .map(|session| session.native_id)
            .collect();
        ids.sort();
        ids
    };
    // Git names the folder with `/`; the agents wrote `\` or `/`.
    assert_eq!(under("C:/code/app"), ["child", "forward", "root"]);
    assert_eq!(under(r"C:\code\app\"), ["child", "forward", "root"]);
    assert_eq!(under("C:/code/app/src"), ["child"]);
}

#[test]
fn continuation_keeps_recent_messages_after_a_long_tool_run() {
    let (_home, store) = indexed();
    let session = &store.sessions_named(&host().id, "0b5c7d1e").unwrap()[0].id;
    let db = &store.connection;
    db.execute("DELETE FROM events WHERE session_id = ?1", [session])
        .unwrap();
    let limit = crate::MAX_LIMIT as i64;
    let insert = |seq: i64, kind: &str| {
        db.execute(
            "INSERT INTO events(session_id, seq, kind, text) VALUES (?1, ?2, ?3, 'message')",
            rusqlite::params![session, seq, kind],
        )
        .unwrap();
    };
    for seq in 0..limit {
        insert(seq, "user");
        insert(limit + seq + 1, "tool_result");
    }
    let (messages, omitted) = store.recent_messages(session).unwrap();
    assert!(!omitted);
    assert_eq!(messages.len(), crate::MAX_LIMIT);
    insert(limit, "agent");
    let (messages, omitted) = store.recent_messages(session).unwrap();
    assert!(omitted);
    assert_eq!(messages.len(), crate::MAX_LIMIT);
    assert_eq!(messages[0].seq, 1);
    assert_eq!(messages.last().unwrap().seq, limit);
    assert_eq!(messages.last().unwrap().kind, EventKind::Agent);
    assert!(store.recent_messages("elsewhere").unwrap().0.is_empty());
}

#[test]
fn antigravity_chats_are_searchable_after_restart_and_resume_by_conversation_id() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".gemini/antigravity-cli");
    fs::create_dir_all(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("conversation_summaries.db")).unwrap();
    db.execute_batch("CREATE TABLE conversation_summaries(
        conversation_id, title, workspace_uris, last_modified_time, step_count, parent_conversation_id
    );").unwrap();
    let ids = [
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    ];
    let folder = home.path().join("a folder");
    let uris =
        serde_json::json!([url::Url::from_directory_path(&folder).unwrap().as_str()]).to_string();
    let transcript = |id: &uuid::Uuid| {
        dir.join(format!(
            "brain/{id}/.system_generated/logs/transcript.jsonl"
        ))
    };
    for (i, id) in ids.iter().enumerate() {
        db.execute("INSERT INTO conversation_summaries VALUES (?1,'Bug fix',?2,'2026-01-01 10:00:00Z',2,?3)",
            rusqlite::params![id.to_string(),uris, (i==2).then_some("parent")]).unwrap();
        write(
            &transcript(id),
            concat!(
                "{\"type\":\"USER_INPUT\",\"content\":\"ignored<USER_REQUEST>find a needle</USER_REQUEST>\"}\n",
                "{\"type\":\"PLANNER_RESPONSE\",\"content\":\"Solved\",\"thinking\":\"hidden\"}\n"
            ),
        );
    }
    let path = home.path().join("private/traces.sqlite");
    let roots = roots(home.path());
    let mut store = Store::open(&path).unwrap();
    let report = index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    assert_eq!(report.sessions.len(), 2);
    // Traces includes the thinking event, but chat search must exclude it.
    assert_eq!(report.events, 6);
    assert_eq!(
        index(&mut store, &host(), &roots, &redactor(), NOW)
            .unwrap()
            .changed,
        0
    );
    // Rename and move a session in the catalog without touching either log.
    let moved = home.path().join("other folder");
    let uri = url::Url::from_directory_path(&moved).unwrap();
    db.execute(
        "UPDATE conversation_summaries SET title='Retitled', workspace_uris=?1 WHERE conversation_id=?2",
        rusqlite::params![serde_json::json!([uri.as_str()]).to_string(), ids[1].to_string()],
    ).unwrap();
    let report = index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    assert_eq!((report.changed, report.events), (1, 0));
    let report = index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    assert_eq!(report.changed, 0);
    append(
        &transcript(&ids[0]),
        concat!(
            r#"{"type":"PLANNER_RESPONSE","content":"Subsequent reply"}"#,
            "\n"
        ),
    );
    fs::remove_file(transcript(&ids[1])).unwrap();
    let report = index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    // The stored-session scanner replaces just the changed conversation.
    assert_eq!((report.changed, report.events), (1, 4));
    drop(store);
    let store = Store::open_read_only(&path).unwrap().unwrap();
    let search = |query| store.chat_history(&host().id, query, 10, |_| true).unwrap();
    assert!(search("hidden").is_empty());
    assert!(search("ignored").is_empty());
    assert_eq!(search("Antigravity").len(), 2);
    assert_eq!(search("retitled")[0].session.native_id, ids[1].to_string());
    assert_eq!(search("Bug fix").len(), 1);
    let appended = search("subsequent");
    assert_eq!(appended.len(), 1);
    assert_eq!(appended[0].session.native_id, ids[0].to_string());
    // The index retains the other conversation after the log disappears.
    let matches = search("needle");
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].snippet.as_deref(), Some("find a needle"));
    for id in &ids[..2] {
        let row = store
            .sessions_named(&host().id, &id.to_string())
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(row.agent, AgentKind::Antigravity);
        let expected = if id == &ids[0] { &folder } else { &moved };
        assert_eq!(row.cwd.as_deref().map(Path::new), Some(expected.as_path()));
        assert_eq!(row.messages, if id == &ids[0] { 3 } else { 2 });
    }
}
