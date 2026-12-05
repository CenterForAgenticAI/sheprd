//! An agent that drops its conversation in place, as Claude Code does on
//! `/clear`: the chat says so, its meter empties, the agent hears Sheprd's
//! notes again, and the new session is the one kept and resumed.

use super::*;
use crate::context::Prompts;

const CLEARED: &str = "b9d639a6-cea2-4263-878e-dac17ed4a3a7";

fn reset(harness: &mut Harness, session: &str, new: Option<&str>) {
    let crate::harness::Out::Session(inbound) = crate::harness::reset::reset(session, new) else {
        panic!("a reset goes to the session");
    };
    harness.input(Input::Agent(HarnessId::default(), inbound));
}

/// A ready session that told its agent to be brief, then took one turn.
fn talked() -> Harness {
    let mut harness = harness_with(Config {
        prompts: Prompts::with_instructions("Be brief."),
        ..config()
    });
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(id, json!({"protocolVersion": 1, "agentCapabilities": {}}));
    let id = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(id, json!({"sessionId": "s1"}));
    let id = prompt(&mut harness, 0, "hello");
    harness.update(json!({"sessionUpdate": "usage_update", "used": 50_000, "size": 200_000}));
    harness.respond(id, json!({"stopReason": "end_turn"}));
    harness
}

/// The note sent ahead of the newest prompt.
fn last_note(harness: &Harness) -> String {
    harness
        .transcript()
        .entries
        .iter()
        .rev()
        .find_map(|entry| match &entry.kind {
            EntryKind::User { note, .. } => Some(note.clone().unwrap_or_default()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_clear_marks_the_chat_and_moves_it_to_the_new_session() {
    let mut harness = talked();
    let id = prompt(&mut harness, 0, "/clear");
    reset(&mut harness, "s1", Some(CLEARED));
    harness.respond(id, json!({"stopReason": "end_turn"}));
    let notices = harness.notices();
    let (level, text) = notices.last().unwrap();
    assert_eq!(*level, NoticeLevel::Info);
    assert!(text.starts_with("Context cleared"), "{text}");
    let usage = harness.transcript().usage.clone().unwrap();
    assert_eq!((usage.used, usage.size), (0, 200_000));
    assert_eq!(*harness.opened.borrow(), ["s1", CLEARED]);
    assert_eq!(harness.transcript().session.as_ref().unwrap().id, CLEARED);
    // The agent's words now come under the new session.
    harness.input(Input::Agent(
        HarnessId::default(),
        Inbound::Notification {
            method: "session/update".to_owned(),
            params: json!({"sessionId": CLEARED, "update": {"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "fresh"}}}),
        },
    ));
    assert!(
        harness
            .transcript()
            .entries
            .iter()
            .any(|entry| matches!(&entry.kind, EntryKind::Agent { text, .. } if text == "fresh"))
    );
    // It forgot the note it was sent, so the next prompt carries it again.
    prompt(&mut harness, 0, "what now?");
    assert!(last_note(&harness).contains("Be brief."));
}

#[test]
fn a_reset_in_the_same_session_keeps_its_id() {
    let mut harness = talked();
    reset(&mut harness, "s1", None);
    assert!(
        harness
            .notices()
            .last()
            .unwrap()
            .1
            .starts_with("Context cleared")
    );
    assert_eq!(*harness.opened.borrow(), ["s1"]);
    prompt(&mut harness, 0, "again");
    assert!(last_note(&harness).contains("Be brief."));
}

#[test]
fn a_reset_of_another_session_is_ignored() {
    let mut harness = talked();
    let before = harness.notices().len();
    reset(&mut harness, "elsewhere", Some(CLEARED));
    assert_eq!(harness.notices().len(), before);
    assert_eq!(*harness.opened.borrow(), ["s1"]);
}

/// A chat keeping its history in `dir`, started over `load` when given.
fn kept(dir: &std::path::Path, load: Option<&str>) -> Harness {
    let mut harness = harness_with(Config {
        load: load.map(str::to_owned),
        require_load: load.is_some(),
        prompts: Prompts::with_instructions("Be brief."),
        ..config()
    });
    harness.session.keep_history(dir.to_owned());
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    harness
}

#[test]
fn a_cleared_chat_reopens_in_the_new_session_with_its_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = kept(dir.path(), None);
    let id = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(id, json!({"sessionId": "s1"}));
    let turn = prompt(&mut harness, 0, "remember 42");
    harness.agent_says("noted");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    let turn = prompt(&mut harness, 0, "/clear");
    reset(&mut harness, "s1", Some(CLEARED));
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    assert_eq!(*harness.opened.borrow(), ["s1", CLEARED]);
    // Writes what is pending.
    drop(harness);

    let mut harness = kept(dir.path(), Some(CLEARED));
    let load = harness.last_request("session/load");
    assert_eq!(load["params"]["sessionId"], CLEARED);
    harness.respond(load["id"].as_i64().unwrap(), json!({}));
    assert_eq!(*harness.opened.borrow(), [CLEARED]);
    assert_eq!(harness.transcript().session.as_ref().unwrap().id, CLEARED);
    let count = |text: &str| {
        harness
            .transcript()
            .entries
            .iter()
            .filter(|entry| entry.kind.text() == Some(text))
            .count()
    };
    assert_eq!((count("remember 42"), count("noted")), (1, 1));
    let cleared = harness
        .notices()
        .iter()
        .filter(|(_, text)| text.starts_with("Context cleared"))
        .count();
    assert_eq!(cleared, 1);
    // The new session never heard the notes sent before the clear.
    prompt(&mut harness, 0, "what did I ask?");
    assert!(last_note(&harness).contains("Be brief."));
}
