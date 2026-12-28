//! The brief a chat starts with, and briefs marked again on a continued
//! session.

use super::*;
use sheprd_chat_protocol::{Brief, Entry, EntryId};

const BRIEF: &str = "Task: make the iOS app use the hosted push relay.";

/// The session's start up to the agent's `initialize` answer, before any
/// session opens.
fn initialized(harness: &mut Harness) {
    harness.session.start();
    let initialize = harness.last_request("initialize");
    harness.respond(
        initialize["id"].as_i64().unwrap(),
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
}

fn open(harness: &mut Harness, method: &str) {
    let request = harness.last_request(method);
    harness.respond(request["id"].as_i64().unwrap(), json!({"sessionId": "s1"}));
}

#[test]
fn the_brief_waits_for_the_session_then_goes_first_and_is_marked() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness_with(config());
    harness.session.keep_briefs(dir.path().to_owned());
    initialized(&mut harness);
    harness.session.brief(crate::briefs::Brief {
        from: Some(Agent::Codex),
        text: BRIEF.to_owned(),
    });
    // Queued while the session opens, like a client's prompt.
    assert_eq!(harness.transcript().queued.len(), 1);
    open(&mut harness, "session/new");
    let request = harness.last_request("session/prompt");
    assert!(
        request["params"]["prompt"]
            .to_string()
            .contains("hosted push relay")
    );
    let transcript = harness.transcript();
    let entry = transcript
        .entries
        .iter()
        .find(|entry| matches!(entry.kind, EntryKind::User { .. }))
        .unwrap();
    assert_eq!(entry.kind.text(), Some(BRIEF));
    assert_eq!(
        transcript.briefs,
        [Brief {
            entry: entry.id,
            from: Some(Agent::Codex),
        }]
    );
    // Kept for the agent's session, so a continued chat marks it again.
    let kept = crate::briefs::load(dir.path(), "s1").briefs;
    assert_eq!(kept, [crate::briefs::Known::of(BRIEF, Some(Agent::Codex))]);
}

#[test]
fn a_prompt_the_person_types_is_not_a_brief() {
    let mut harness = ready();
    prompt(&mut harness, 0, "fix the bug");
    assert!(harness.transcript().briefs.is_empty());
}

#[test]
fn a_continued_session_marks_the_brief_its_log_replays() {
    let dir = tempfile::tempdir().unwrap();
    let creator = sheprd_chat_protocol::EndpointId::random().chat_target();
    crate::briefs::save_creator(dir.path(), "s1", &creator, None, None).unwrap();
    let known = crate::briefs::Known::of(BRIEF, Some(Agent::Claude));
    crate::briefs::save(dir.path(), "s1", known).unwrap();
    let mut history = Transcript::new("Claude");
    history.entries = vec![
        Entry {
            id: EntryId(1),
            // As Claude's log holds it: in the envelope pasted text gets.
            kind: EntryKind::User {
                guest: None,
                text: format!("<pasted_content id=\"0e15\">\n{BRIEF}\n</pasted_content>"),
                files: 0,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::User {
                guest: None,
                text: "carry on".to_owned(),
                files: 0,
                note: None,
            },
        },
    ];
    let mut harness = harness_with(Config {
        history: Some(history),
        load: Some("s1".to_owned()),
        ..config()
    });
    harness.session.keep_briefs(dir.path().to_owned());
    let transcript = harness.transcript();
    assert_eq!(transcript.creator.as_ref(), Some(&creator));
    // Shown without the envelope.
    assert_eq!(transcript.entries[0].kind.text(), Some(BRIEF));
    assert_eq!(
        transcript.briefs,
        [Brief {
            entry: EntryId(1),
            from: Some(Agent::Claude),
        }]
    );
}

#[test]
fn a_replayed_prompt_matching_a_kept_brief_is_marked_as_it_arrives() {
    let dir = tempfile::tempdir().unwrap();
    crate::briefs::save(dir.path(), "s1", crate::briefs::Known::of(BRIEF, None)).unwrap();
    let mut harness = harness_with(Config {
        load: Some("s1".to_owned()),
        ..config()
    });
    harness.session.keep_briefs(dir.path().to_owned());
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let load = harness.last_request("session/load");
    // An ACP agent replays its history as updates before the load answers.
    harness.input(Input::Agent(
        HarnessId::default(),
        Inbound::Notification {
            method: "session/update".to_owned(),
            params: json!({"sessionId": "s1", "update": {"sessionUpdate": "user_message_chunk",
            "content": {"type": "text", "text": BRIEF}}}),
        },
    ));
    harness.respond(load["id"].as_i64().unwrap(), json!({}));
    let transcript = harness.transcript();
    let entry = transcript
        .entries
        .iter()
        .find(|entry| entry.kind.text() == Some(BRIEF))
        .unwrap();
    assert_eq!(
        transcript.briefs,
        [Brief {
            entry: entry.id,
            from: None
        }]
    );
}

#[test]
fn a_worker_resumes_with_its_creator_even_without_a_brief() {
    let dir = tempfile::tempdir().unwrap();
    let creator = sheprd_chat_protocol::EndpointId::random().chat_target();
    let mut worker = harness_with(config());
    worker.session.transcript.creator = Some(creator.clone());
    worker.session.keep_briefs(dir.path().to_owned());
    initialized(&mut worker);
    open(&mut worker, "session/new");

    // A bare chat can close before any prompt. A worktree worker gets an
    // ordinary Command::Prompt after opening, without calling brief().
    for send_prompt in [false, true] {
        if send_prompt {
            prompt(&mut worker, 0, "Run the widget tests");
        }
        let mut resumed = harness_with(Config {
            load: Some("s1".to_owned()),
            ..config()
        });
        resumed.session.keep_briefs(dir.path().to_owned());
        assert_eq!(resumed.transcript().creator.as_ref(), Some(&creator));
        assert!(resumed.transcript().briefs.is_empty());
    }
}

/// A resumed creator listens elsewhere, so a worker keeps its thread too and
/// can name it even once it is closed.
#[test]
fn a_worker_resumes_with_its_creators_thread_and_title() {
    use sheprd_chat_protocol::thread::{CreatorThread, Record, Thread, ThreadId};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("briefs");
    let id = ThreadId::random();
    Record {
        created_ms: 1,
        cwd: std::env::temp_dir(),
        thread: Thread::new(id, Agent::Claude),
        title: "Plan the release".into(),
        updated_ms: 2,
    }
    .write(&root.path().join("threads"))
    .unwrap();
    let mut worker = harness_with(config());
    worker.session.transcript.creator =
        Some(sheprd_chat_protocol::EndpointId::random().chat_target());
    worker.session.transcript.creator_thread = Some(CreatorThread { id, title: None });
    worker.session.keep_briefs(dir.clone());
    initialized(&mut worker);
    open(&mut worker, "session/new");

    let mut resumed = harness_with(Config {
        load: Some("s1".to_owned()),
        ..config()
    });
    resumed.session.keep_briefs(dir);
    for transcript in [worker.transcript(), resumed.transcript()] {
        assert_eq!(
            transcript.creator_thread,
            Some(CreatorThread {
                id,
                title: Some("Plan the release".into()),
            })
        );
    }
}

/// A link saved before threads were kept finds the thread while the creator
/// still has the restore record of the endpoint the link names.
#[test]
fn a_link_without_a_thread_is_traced_through_the_creators_restore_record() {
    use sheprd_chat_protocol::{EndpointId, restore::Record, thread::ThreadId};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("briefs");
    let (endpoint, id) = (EndpointId::random(), ThreadId::random());
    Record {
        adapter: false,
        agent: Agent::Claude,
        cwd: std::env::temp_dir(),
        endpoint: endpoint.clone(),
        pane: "w1:p1".into(),
        session: "parent".into(),
        socket: std::env::temp_dir().join("herdr.sock"),
        thread: Some(id),
        pi_program: None,
    }
    .write(&root.path().join("restore"))
    .unwrap();
    for (creator, found) in [
        (endpoint.chat_target(), Some(id)),
        (EndpointId::random().chat_target(), None),
    ] {
        crate::briefs::save_creator(&dir, "s1", &creator, None, None).unwrap();
        let mut resumed = harness_with(Config {
            load: Some("s1".to_owned()),
            ..config()
        });
        resumed.session.keep_briefs(dir.clone());
        let thread = resumed.transcript().creator_thread.as_ref();
        assert_eq!(thread.map(|thread| thread.id), found);
    }
}

/// Its creator matches reports to the work it started by this name.
#[test]
fn a_resumed_worker_reports_under_the_task_it_was_started_with() {
    use sheprd_chat_protocol::{EndpointId, WorkerMessage};
    let dir = tempfile::tempdir().unwrap();
    let creator = EndpointId::random();
    let mut worker = harness_with(config());
    worker.session.transcript.creator = Some(creator.chat_target());
    worker
        .session
        .take_task(Some("Fix the relay".into()), Some(creator.clone()));
    worker.session.keep_briefs(dir.path().to_owned());
    initialized(&mut worker);
    open(&mut worker, "session/new");

    // Continuing it twice must not lose the name either.
    for _ in 0..2 {
        let mut resumed = harness_with(Config {
            load: Some("s1".to_owned()),
            ..config()
        });
        resumed.session.keep_briefs(dir.path().to_owned());
        initialized(&mut resumed);
        open(&mut resumed, "session/load");
        let message = WorkerMessage {
            from: creator.clone(),
            thread: None,
            agent: Some(Agent::Codex),
            text: "Add a test too.".into(),
        };
        resumed.command(
            0,
            Command::MessageWorker {
                message: Box::new(message),
            },
        );
        let sent = resumed.last_request("session/prompt");
        resumed.agent_says("Added.");
        resumed.respond(
            sent["id"].as_i64().unwrap(),
            json!({"stopReason": "end_turn"}),
        );
        let later = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let report = resumed.session.due_report(later).unwrap();
        assert_eq!(report.label, "Fix the relay");
    }
}
