//! A sleeping chat's conversation waits on disk, and is back before
//! anything reads it.

use std::time::{Duration, Instant};

use sheprd_chat_protocol::ServerMessage;

use super::*;

fn later(seconds: u64) -> Instant {
    Instant::now() + Duration::from_secs(seconds)
}

/// A chat with a finished turn whose agent went to sleep, and its
/// conversation from before.
fn asleep(dir: &std::path::Path, id: ThreadId) -> (Harness, Transcript) {
    let mut chat = kept(dir, id, None);
    chat.session.configure_idle(30);
    chat.session.config.given = crate::mcp::Given::Launched { reads: true };
    let turn = prompt(&mut chat, 1, "first");
    chat.agent_says("answer");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    assert!(chat.session.idle_at(later(31 * 60), |_, _| true));
    let before = chat.transcript().clone();
    assert!(before.asleep && before.entries.len() >= 2);
    (chat, before)
}

/// [`asleep`], once its conversation left memory.
fn shelved(dir: &std::path::Path, id: ThreadId) -> (Harness, Transcript) {
    let (mut chat, before) = asleep(dir, id);
    let hour = later(60 * 60);
    assert!(chat.session.next_tick().is_some_and(|due| due <= hour));
    assert!(!chat.session.idle_at(hour, |_, _| panic!()));
    assert!(chat.session.shelf.holds());
    assert_eq!(chat.transcript().entries.capacity(), 0);
    (chat, before)
}

#[test]
fn a_client_gets_the_whole_conversation_and_it_leaves_memory_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    // Nothing is left to wait for.
    assert_eq!(chat.session.shelf.deadline(), None);
    let client = chat.subscribe(2, false, None);
    let messages = drain(&client);
    let ServerMessage::Snapshot { transcript, .. } = &messages[1] else {
        panic!("snapshot")
    };
    assert_eq!(transcript.entries, before.entries);
    // Shortly after, a client may still ask for more.
    assert!(!chat.session.idle_at(later(5), |_, _| panic!()));
    assert_eq!(chat.transcript().entries, before.entries);
    chat.session.idle_at(later(11), |_, _| panic!());
    assert!(chat.session.shelf.holds());
}

#[test]
fn a_wake_brings_the_conversation_back_and_it_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    chat.input(Input::Command {
        conn: ConnId(1),
        id: CommandId::random(),
        command: Command::Wake,
    });
    assert!(!chat.transcript().asleep);
    assert_eq!(chat.transcript().entries, before.entries);
    chat.session.shelve_at(later(60 * 60));
    assert_eq!(chat.transcript().entries, before.entries);
}

#[test]
fn a_change_to_the_conversation_brings_it_back_first() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    chat.session.notice(NoticeLevel::Info, "news".into());
    let entries = &chat.transcript().entries;
    assert_eq!(entries[..entries.len() - 1], before.entries);
    // It goes away again without another input.
    assert!(chat.session.shelf.deadline().is_some());
}

#[test]
fn ending_a_shelved_chat_saves_all_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let (mut chat, before) = shelved(dir.path(), id);
    chat.input(Input::Shutdown);
    assert_eq!(chat.transcript().entries, before.entries);
    drop(chat);
    let saved = contents(dir.path(), &id).entries;
    for text in ["first", "answer"] {
        assert!(
            saved.iter().any(|entry| match &entry.kind {
                EntryKind::User { text: said, .. } | EntryKind::Agent { text: said } =>
                    said == text,
                _ => false,
            }),
            "{text} is gone"
        );
    }
}

#[test]
fn a_conversation_that_cannot_be_written_stays_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = asleep(dir.path(), ThreadId::random());
    chat.session.keep.as_mut().unwrap().dir = dir.path().join("missing");
    chat.session.shelve_at(later(60 * 60));
    assert!(!chat.session.shelf.holds());
    assert_eq!(chat.transcript().entries, before.entries);
}
