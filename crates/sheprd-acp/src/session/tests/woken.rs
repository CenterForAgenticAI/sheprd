//! Replies a background task woke the agent for, with no prompt running.

use std::time::{Duration, Instant};

use super::*;
use sheprd_chat_protocol::{EndpointId, TurnEnd, TurnSummary};

fn ends(harness: &mut Harness, session: &str, stop: Value) {
    harness.input(Input::Agent(
        HarnessId::default(),
        Inbound::Notification {
            method: crate::harness::woken::METHOD.to_owned(),
            params: json!({"sessionId": session, "durationMs": 4200, "stopReason": stop}),
        },
    ));
}

fn turns_of(harness: &Harness) -> Vec<TurnSummary> {
    harness
        .transcript()
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::Turn(turn) => Some(turn.clone()),
            _ => None,
        })
        .collect()
}

fn answered(harness: &mut Harness, stop: &str) {
    let id = prompt(harness, 0, "watch CI");
    harness.agent_says("Watching.");
    harness.respond(id, json!({"stopReason": stop}));
}

#[test]
fn a_woken_reply_ends_with_its_time() {
    let mut harness = ready();
    answered(&mut harness, "end_turn");
    let before = now_ms();
    harness.agent_says("CI passed.");
    ends(&mut harness, "s1", json!("end_turn"));
    let turns = turns_of(&harness);
    assert_eq!(turns.len(), 2);
    assert_eq!((turns[1].duration_ms, turns[1].end), (4200, TurnEnd::Done));
    assert!(turns[1].ended_ms.unwrap() >= before);
    assert_eq!(harness.transcript().last_turn_ended_ms(), turns[1].ended_ms);
    assert_eq!(harness.transcript().status, Status::Idle);

    harness.agent_says("CI broke.");
    ends(&mut harness, "s1", Value::Null);
    assert_eq!(turns_of(&harness)[2].end, TurnEnd::Failed);
}

#[test]
fn a_woken_reply_that_is_only_a_picture_ends_with_its_time() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.png"), linked_pictures::PNG).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    answered(&mut harness, "end_turn");
    harness.agent_says("![A](a.png)");
    ends(&mut harness, "s1", json!("end_turn"));
    let [.., shown, end] = harness.transcript().entries.as_slice() else {
        panic!("no reply");
    };
    assert!(matches!(shown.kind, EntryKind::Image { .. }));
    assert!(matches!(end.kind, EntryKind::Turn(_)));
}

#[test]
fn a_wake_that_says_nothing_or_is_not_ours_adds_no_line() {
    let mut harness = ready();
    answered(&mut harness, "end_turn");
    ends(&mut harness, "s1", json!("end_turn"));
    harness.agent_says("CI passed.");
    ends(&mut harness, "other", json!("end_turn"));
    assert_eq!(turns_of(&harness).len(), 1);

    // A prompt sent meanwhile ends with its own answer.
    let id = prompt(&mut harness, 0, "and now?");
    harness.agent_says("Merging.");
    ends(&mut harness, "s1", json!("end_turn"));
    assert_eq!(turns_of(&harness).len(), 1);
    harness.respond(id, json!({"stopReason": "end_turn"}));
    assert_eq!(turns_of(&harness).len(), 2);
}

#[test]
fn a_chat_the_person_stopped_stays_stopped() {
    let mut harness = ready();
    answered(&mut harness, "cancelled");
    harness.agent_says("CI passed.");
    ends(&mut harness, "s1", json!("end_turn"));
    let turns = turns_of(&harness);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].end, TurnEnd::Cancelled);
}

#[test]
fn a_worker_does_not_report_again_for_a_woken_reply() {
    let mut harness = ready();
    harness
        .session
        .delegate("Fix the relay", None, Some(EndpointId::random()));
    answered(&mut harness, "end_turn");
    let later = Instant::now() + Duration::from_secs(600);
    assert!(harness.session.due_report(later).is_some());
    harness.agent_says("CI passed.");
    ends(&mut harness, "s1", json!("end_turn"));
    assert_eq!(turns_of(&harness).len(), 2);
    assert!(harness.session.due_report(later).is_none());
}
