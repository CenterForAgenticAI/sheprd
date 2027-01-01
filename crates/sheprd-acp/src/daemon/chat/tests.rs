use sheprd_chat_protocol::thread::Thread;

use super::*;

#[test]
fn a_chat_between_two_agents_keeps_the_session_its_thread_names() {
    let id = ThreadId::random();
    let mut tracker = WorkerTracker::new(id);
    let mut thread = Thread::new(id, Agent::Claude);
    thread.opened("s1");
    let mut transcript = Transcript::new("Codex".to_owned());
    transcript.thread = Some(thread);
    let update = tracker.apply_snapshot(&transcript);
    assert_eq!(update.session_id.as_deref(), Some("s1"));

    // The agent taking over for good has no session to continue yet.
    if let Some(thread) = &mut transcript.thread {
        thread.switch(Agent::Codex, None);
    }
    assert_eq!(tracker.apply_snapshot(&transcript).session_id, None);
}

#[test]
fn private_commands_never_become_recovery_context() {
    use sheprd_chat_protocol::{Entry, EntryId, Tool, ToolKind};
    let mut tracker = WorkerTracker::new(ThreadId::random());
    let mut transcript = Transcript::new("Codex");
    let call = |id, kind, title: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: id.to_string(),
            kind,
            status: ToolStatus::InProgress,
            title: title.to_owned(),
            content: Vec::new(),
            locations: Vec::new(),
            parent: None,
            started_ms: None,
        }),
    };
    let personal = call(2, ToolKind::UserCommand, "private command");
    transcript.entries = vec![call(1, ToolKind::Execute, "agent step"), personal.clone()];
    assert_eq!(
        tracker.apply_snapshot(&transcript).last_tool.as_deref(),
        Some("agent step")
    );
    assert!(
        tracker
            .apply_change(Change::Push {
                entry: personal.clone()
            })
            .is_none()
    );
    assert!(
        tracker
            .apply_change(Change::Replace { entry: personal })
            .is_none()
    );
    assert_eq!(tracker.last_tool.as_deref(), Some("agent step"));
}
