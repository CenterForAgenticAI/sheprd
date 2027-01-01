//! A chat that ends before its own agent heard what another one answered
//! tells it once it is started again.

use sheprd_chat_protocol::{Once, OnceContext};

use super::*;
use crate::session::tests::harnesses::requests;
use crate::session::tests::threads::{reply, say_as, start};

/// A kept chat whose agent answered "hello", then lent to Codex, which was
/// sent "small thing" and said "Done by Codex"; returns the turn's id.
fn lent(dir: &std::path::Path, id: ThreadId) -> (Harness, i64) {
    let mut harness = kept(dir, id, None);
    let turn = prompt(&mut harness, 1, "hello");
    harness.agent_says("Hi there");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    harness.command(
        1,
        Command::PromptOnce {
            text: "small thing".to_owned(),
            attachments: Vec::new(),
            origin: None,
            once: Once {
                agent: Some(Agent::Codex),
                model: None,
                context: OnceContext::Short,
            },
            relayed: false,
        },
    );
    let (outbox, open) = start(&mut harness, 1, json!({"loadSession": true}));
    respond_as(
        &mut harness,
        1,
        open["id"].as_i64().unwrap(),
        json!({"sessionId": "once"}),
    );
    let turn = requests(&outbox).remove(0)["id"].as_i64().unwrap();
    say_as(&mut harness, 1, "once", reply("Done by Codex"));
    (harness, turn)
}

fn unheard(dir: &std::path::Path, id: &ThreadId) -> Option<EntryId> {
    record(dir, id).unwrap().thread.unheard_after
}

/// Starts the chat again on its own session, and returns its next prompt
/// once answered.
fn next_prompt(dir: &std::path::Path, id: ThreadId) -> String {
    let mut harness = kept(dir, id, Some("s1"));
    harness.command(
        1,
        Command::Prompt {
            text: "go on".to_owned(),
            attachments: Vec::new(),
            origin: None,
        },
    );
    let sent = harness.last_request("session/prompt");
    harness.respond(
        sent["id"].as_i64().unwrap(),
        json!({"stopReason": "end_turn"}),
    );
    sent["params"]["prompt"].to_string()
}

#[test]
fn an_answer_the_chats_agent_never_heard_of_outlasts_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let (mut harness, turn) = lent(dir.path(), id);
    respond_as(&mut harness, 1, turn, json!({"stopReason": "end_turn"}));
    let (_outbox, open) = start(&mut harness, 2, json!({"loadSession": true}));
    assert_eq!(open["params"]["sessionId"], "s1");
    respond_as(&mut harness, 2, open["id"].as_i64().unwrap(), json!({}));
    assert!(unheard(dir.path(), &id).is_some());
    drop(harness);

    // Started again and ended before any prompt, it still has to be told.
    drop(kept(dir.path(), id, Some("s1")));
    assert!(unheard(dir.path(), &id).is_some());

    let sent = next_prompt(dir.path(), id);
    assert!(sent.contains("your earlier session"), "{sent}");
    assert!(sent.contains("User: small thing"), "{sent}");
    assert!(sent.contains("Agent: Done by Codex"), "{sent}");
    assert!(!sent.contains("hello"), "it still has what it said: {sent}");

    // Told once, it is not told again.
    assert_eq!(unheard(dir.path(), &id), None);
    assert!(!next_prompt(dir.path(), id).contains("small thing"));
}

#[test]
fn a_chat_lost_while_another_agent_answers_tells_its_own_what_was_asked() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let (harness, _) = lent(dir.path(), id);
    // What is recorded to continue is the chat's own session throughout.
    let kept = record(dir.path(), &id).unwrap().thread;
    assert_eq!(kept.continues(), Some((Agent::Claude, "s1")));
    assert_eq!(harness.transcript().session.as_ref().unwrap().id, "s1");
    drop(harness);

    assert!(next_prompt(dir.path(), id).contains("User: small thing"));
}

#[test]
fn a_switch_is_noted_until_the_new_agent_heard_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    let codex = handed_to_codex(&mut harness);
    assert_eq!(unheard(dir.path(), &id), Some(EntryId(0)));

    // Its next prompt carried the conversation, so nothing is left to tell.
    let (turn, _) = sent_prompt(&mut harness, &codex, "go on");
    respond_as(&mut harness, 1, turn, json!({"stopReason": "end_turn"}));
    assert_eq!(unheard(dir.path(), &id), None);
}
