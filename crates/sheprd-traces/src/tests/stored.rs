//! Sessions agents keep in their own databases: Antigravity and OpenCode.
use super::*;
use rusqlite::{Connection, params};

const QUIET: i64 = NOW - 3_600_000;

fn antigravity(home: &Path) -> Connection {
    let dir = home.join(".gemini/antigravity-cli");
    write(
        &dir.join("brain/c-1/.system_generated/logs/transcript.jsonl"),
        concat!(
            r#"{"type":"USER_INPUT","source":"USER_EXPLICIT","created_at":"2026-12-01T10:00:00Z","content":"<USER_REQUEST>\nAdd dark mode\n</USER_REQUEST>\n<META>x</META>"}"#,
            "\n",
            r#"{"type":"PLANNER_RESPONSE","source":"MODEL","created_at":"2026-12-01T10:00:05Z","model":"gemini-neon","input_tokens":10,"output_tokens":4,"thinking":"hm","content":"On it","tool_calls":[{"name":"view_file","args":{"path":"a.css"}}]}"#,
            "\n",
            r#"{"type":"GENERIC","source":"MODEL","created_at":"2026-12-01T10:00:06Z","content":"body {}"}"#,
            "\n",
            r#"{"type":"SYSTEM_MESSAGE","source":"SYSTEM","created_at":"2026-12-01T10:00:07Z","content":"secret system note"}"#,
            "\n",
        ),
    );
    let db = Connection::open(dir.join("conversation_summaries.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT, step_count INTEGER,
            last_modified_time datetime, workspace_uris TEXT, parent_conversation_id TEXT);
         INSERT INTO conversation_summaries VALUES
            ('c-1','Dark mode',4,'2026-12-01 10:00:07.070211158+00:00','[\"file:///home/me/my%20app\"]',''),
            ('child','Sub',4,'2026-12-01 10:00:07+00:00','[]','c-1'),
            ('empty','',0,'2026-12-01 10:00:07+00:00','[]',''),
            ('../escape','Bad',4,'2026-12-01 10:00:07+00:00','[]','');",
    )
    .unwrap();
    db
}

fn opencode(home: &Path) -> Connection {
    let dir = home.join(".local/share/opencode");
    fs::create_dir_all(&dir).unwrap();
    let db = Connection::open(dir.join("opencode.db")).unwrap();
    db.execute_batch(
        r#"PRAGMA journal_mode = WAL;
         CREATE TABLE session (id TEXT, parent_id TEXT, directory TEXT, title TEXT,
            time_created INTEGER, time_updated INTEGER);
         CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
         CREATE TABLE part (id TEXT, message_id TEXT, session_id TEXT, data TEXT);
         INSERT INTO message VALUES
            ('m1','ses_1',1000,'{"role":"user"}'),
            ('m2','ses_1',2000,'{"role":"assistant","modelID":"big","tokens":{"input":5,"output":7,"cache":{"read":3,"write":0}}}');
         INSERT INTO part VALUES
            ('p1','m1','ses_1','{"type":"text","text":"Fix the parser"}'),
            ('p2','m2','ses_1','{"type":"reasoning","text":"think"}'),
            ('p3','m2','ses_1','{"type":"tool","tool":"read","state":{"status":"completed","input":{"path":"x"},"output":"ok"}}'),
            ('p4','m2','ses_1','{"type":"text","text":"Done"}');"#,
    )
    .unwrap();
    for (id, parent) in [("ses_1", None), ("ses_2", Some("ses_1"))] {
        db.execute(
            "INSERT INTO session VALUES (?1, ?2, '/home/me/api', 'Parser', 1000, ?3)",
            params![id, parent, QUIET],
        )
        .unwrap();
    }
    db
}

fn kinds(store: &Store, id: &str) -> Vec<EventKind> {
    let events = store.events(id, 0, 100).unwrap();
    events.iter().map(|event| event.kind).collect()
}

fn scan(store: &mut Store, home: &Path, now: i64) -> crate::Report {
    index(store, &host(), &roots(home), &redactor(), now).unwrap()
}

#[test]
fn antigravity_conversations_are_indexed_from_their_transcripts() {
    let home = tempfile::tempdir().unwrap();
    let _db = antigravity(home.path());
    let mut store = Store::in_memory().unwrap();
    let report = scan(&mut store, home.path(), NOW);
    assert_eq!((report.changed, report.skipped), (1, Vec::new()));
    let sessions = store.sessions(Some(AgentKind::Antigravity), 10).unwrap();
    let [session] = sessions.as_slice() else {
        panic!("only the top-level conversation: {sessions:?}");
    };
    assert_eq!(session.native_id, "c-1");
    assert_eq!(session.title.as_deref(), Some("Dark mode"));
    assert_eq!(session.cwd.as_deref(), Some("/home/me/my app"));
    assert_eq!(session.model.as_deref(), Some("gemini-neon"));
    assert_eq!(
        (session.messages, session.tokens_in, session.tokens_out),
        (2, 10, 4)
    );
    assert_eq!(
        kinds(&store, &session.id),
        [
            EventKind::User,
            EventKind::Thinking,
            EventKind::Agent,
            EventKind::ToolCall,
            EventKind::ToolResult,
        ]
    );
    let events = store.events(&session.id, 0, 10).unwrap();
    assert_eq!(events[0].text, "Add dark mode");
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 0);
}

#[test]
fn a_missing_transcript_is_looked_for_again_and_takes_nothing_away() {
    let home = tempfile::tempdir().unwrap();
    let db = antigravity(home.path());
    let transcript = home
        .path()
        .join(".gemini/antigravity-cli/brain/c-1/.system_generated/logs/transcript.jsonl");
    let text = fs::read(&transcript).unwrap();
    let mut store = Store::in_memory().unwrap();
    let messages = |store: &Store| -> Vec<_> {
        let sessions = store.sessions(Some(AgentKind::Antigravity), 10).unwrap();
        sessions.iter().map(|session| session.messages).collect()
    };
    fs::remove_file(&transcript).unwrap();
    let report = scan(&mut store, home.path(), NOW);
    assert_eq!((report.changed, report.skipped), (0, Vec::new()));
    fs::write(&transcript, "").unwrap();
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 0);
    // The summary says nothing new once it is written.
    fs::write(&transcript, text).unwrap();
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 1);
    assert_eq!(messages(&store), [2]);
    // Gone again, with a later change: what was said stays.
    fs::remove_file(&transcript).unwrap();
    db.execute(
        "UPDATE conversation_summaries SET last_modified_time = '2026-12-01 10:05:00+00:00'
         WHERE conversation_id = 'c-1'",
        [],
    )
    .unwrap();
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 0);
    assert_eq!(messages(&store), [2]);
}

#[test]
fn opencode_sessions_are_indexed_and_replaced_once_quiet() {
    let home = tempfile::tempdir().unwrap();
    let db = opencode(home.path());
    let mut store = Store::in_memory().unwrap();
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 1);
    let read = |store: &Store| {
        let mut sessions = store.sessions(Some(AgentKind::Opencode), 10).unwrap();
        assert_eq!(sessions.len(), 1, "a subagent is not a session");
        sessions.remove(0)
    };
    let session = read(&store);
    assert_eq!(session.cwd.as_deref(), Some("/home/me/api"));
    assert_eq!(
        (session.messages, session.tokens_in, session.tokens_out),
        (2, 8, 7)
    );
    assert_eq!(
        kinds(&store, &session.id),
        [
            EventKind::User,
            EventKind::Thinking,
            EventKind::ToolCall,
            EventKind::ToolResult,
            EventKind::Agent,
        ]
    );

    db.execute_batch(
        r#"INSERT INTO part VALUES ('p5','m2','ses_1','{"type":"text","text":"More"}')"#,
    )
    .unwrap();
    db.execute("UPDATE session SET time_updated = ?1", [NOW - 1_000])
        .unwrap();
    assert_eq!(
        scan(&mut store, home.path(), NOW).changed,
        0,
        "still being written"
    );
    assert_eq!(scan(&mut store, home.path(), NOW + 120_000).changed, 1);
    let session = read(&store);
    assert_eq!((session.messages, session.tokens_out), (3, 7));
}

#[test]
fn a_long_opencode_session_is_indexed_to_its_end() {
    let home = tempfile::tempdir().unwrap();
    let mut db = opencode(home.path());
    // More than the parts one session was once read up to.
    let more = 25_000;
    let fill = db.transaction().unwrap();
    for part in 0..more {
        let data = format!(r#"{{"type":"text","text":"reply {part}"}}"#);
        fill.execute(
            "INSERT INTO part VALUES (?1, 'm2', 'ses_1', ?2)",
            params![format!("q{part:06}"), data],
        )
        .unwrap();
    }
    fill.commit().unwrap();
    let mut store = Store::in_memory().unwrap();
    let report = scan(&mut store, home.path(), NOW);
    assert_eq!((report.changed, report.sessions.len()), (1, 1));
    let session = store.sessions(Some(AgentKind::Opencode), 10).unwrap();
    assert_eq!(
        (session[0].messages, session[0].tokens_out),
        (2 + more, 7),
        "its message's tokens count once"
    );
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 0);

    // Read again, it replaces its earlier pieces rather than adding to them.
    db.execute("UPDATE session SET time_updated = time_updated + 1", [])
        .unwrap();
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 1);
    let session = store.sessions(Some(AgentKind::Opencode), 10).unwrap();
    assert_eq!(session[0].messages, 2 + more);
}

#[test]
fn a_long_transcript_is_indexed_past_a_record_too_long_to_keep() {
    let home = tempfile::tempdir().unwrap();
    let _db = antigravity(home.path());
    let path = home
        .path()
        .join(".gemini/antigravity-cli/brain/c-1/.system_generated/logs/transcript.jsonl");
    let mut text = fs::read_to_string(&path).unwrap();
    let reply = |content: &str| {
        format!(
            "{{\"type\":\"PLANNER_RESPONSE\",\"source\":\"MODEL\",\"content\":\"{content}\"}}\n"
        )
    };
    text.push_str(&reply(&"x".repeat(5 * 1024 * 1024)));
    for part in 0..3_000 {
        text.push_str(&reply(&format!("reply {part}")));
    }
    fs::write(&path, text).unwrap();
    let mut store = Store::in_memory().unwrap();
    assert_eq!(scan(&mut store, home.path(), NOW).changed, 1);
    let session = store.sessions(Some(AgentKind::Antigravity), 10).unwrap();
    assert_eq!(session[0].messages, 2 + 3_000);
}

#[test]
fn an_unreadable_database_is_reported_and_other_agents_still_index() {
    let home = tempfile::tempdir().unwrap();
    write(
        &home.path().join(".local/share/opencode/opencode.db"),
        "not a database, at all",
    );
    write(&claude_file(home.path()), fixtures::CLAUDE);
    let mut store = Store::in_memory().unwrap();
    let report = scan(&mut store, home.path(), NOW);
    assert_eq!((report.changed, report.skipped.len()), (1, 1));
}

/// Connected computers refuse a record with a longer folder, or a NUL in it,
/// and with it everything after it.
#[test]
fn a_folder_name_no_computer_would_take_is_cut() {
    let home = tempfile::tempdir().unwrap();
    let db = opencode(home.path());
    db.execute(
        "UPDATE session SET directory = ?1",
        [format!("/a\0b/{}", "é".repeat(600))],
    )
    .unwrap();
    let mut store = Store::in_memory().unwrap();
    scan(&mut store, home.path(), NOW);
    let sessions = store.sessions(Some(AgentKind::Opencode), 10).unwrap();
    let cwd = sessions[0].cwd.as_deref().unwrap();
    assert!(cwd.starts_with("/ab/é") && cwd.len() <= 512 && !cwd.contains('\0'));
}
