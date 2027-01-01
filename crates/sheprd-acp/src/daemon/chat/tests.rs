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
