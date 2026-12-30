//! Workers waking the chat that delegated them.

mod closed;
mod message;

use std::time::{Duration, Instant};

use super::*;
use sheprd_chat_protocol::{
    EndpointId, Rejection, WorkerReport, WorkerState,
    brief::Delegation,
    inbox::{Action, Edit},
};

const LATER: Duration = Duration::from_secs(60);
const MUCH_LATER: Duration = Duration::from_secs(600);

fn worker() -> Harness {
    let mut harness = ready();
    harness.session.delegate(
        "Fix the relay\nand test it",
        None,
        Some(EndpointId::random()),
    );
    harness
}

fn end(harness: &mut Harness, turn: i64, reason: &str) {
    harness.respond(turn, json!({"stopReason": reason}));
}

fn due(harness: &mut Harness, after: Duration) -> Option<WorkerReport> {
    harness.session.due_report(Instant::now() + after)
}

fn report(label: &str, text: &str) -> WorkerReport {
    WorkerReport {
        state: WorkerState::Finished,
        label: label.to_owned(),
        agent: Some(Agent::Codex),
        pane: Some("p_7".to_owned()),
        proof: None,
        running: 0,
        text: text.to_owned(),
    }
}

fn hear(harness: &mut Harness, report: WorkerReport) -> Option<Rejection> {
    let acks = harness.subscribe(9, false, None);
    let id = harness.command(
        9,
        Command::ReportWorker {
            report: Box::new(report),
        },
    );
    drain(&acks)
        .into_iter()
        .find_map(|message| match message {
            ServerMessage::Ack {
                id: acked,
                rejected,
            } if acked == id => Some(rejected),
            _ => None,
        })
        .expect("an answer")
}

#[test]
fn a_finished_worker_reports_its_last_reply_once() {
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    harness.agent_says("Fixed in PR 7.");
    assert!(due(&mut harness, LATER).is_none(), "still working");
    end(&mut harness, turn, "end_turn");
    assert!(harness.session.next_tick().is_some());
    let sent = due(&mut harness, LATER).unwrap();
    assert_eq!(sent.state, WorkerState::Finished);
    assert_eq!(sent.label, "Fix the relay");
    assert_eq!(sent.text, "Fixed in PR 7.");
    assert_eq!(sent.pane.as_deref(), Some("p_1"));
    // What the person asks it next is not the parent's.
    let turn = prompt(&mut harness, 0, "thanks, now the docs");
    end(&mut harness, turn, "end_turn");
    assert!(due(&mut harness, MUCH_LATER).is_none());
}

#[test]
fn a_worker_is_awaited_until_its_report_is_sent() {
    let mut harness = ready();
    let creator = EndpointId::random();
    harness
        .session
        .delegate("Fix the relay", None, Some(creator.clone()));
    let awaited = Some(creator.chat_target());
    let turn = prompt(&mut harness, 0, "Fix the relay");
    assert_eq!(harness.transcript().reports_to, awaited);
    end(&mut harness, turn, "end_turn");
    assert!(harness.transcript().turn.is_none());
    assert!(due(&mut harness, Duration::ZERO).is_none(), "too soon");
    assert_eq!(harness.transcript().reports_to, awaited, "not sent yet");
    assert!(due(&mut harness, LATER).is_some());
    assert_eq!(harness.transcript().reports_to, None);
    // What the person asks it next is not the parent's.
    prompt(&mut harness, 0, "thanks, now the docs");
    assert_eq!(harness.transcript().reports_to, None);
}

#[test]
fn a_worker_whose_commands_still_run_stays_awaited() {
    use sheprd_chat_protocol::{Activity, ActivityKind, ActivityState};
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    harness.session.emit(Change::Activity {
        activity: Activity {
            call_id: "tests".to_owned(),
            detail: None,
            finished_ms: None,
            hidden_steps: Vec::new(),
            kind: ActivityKind::Shell,
            label: "just test".to_owned(),
            started_ms: 1,
            state: ActivityState::Running,
            stoppable: false,
        },
    });
    end(&mut harness, turn, "end_turn");
    assert!(due(&mut harness, LATER).is_none(), "its command still runs");
    assert!(harness.transcript().reports_to.is_some());
    assert_eq!(due(&mut harness, MUCH_LATER).unwrap().running, 1);
    assert_eq!(harness.transcript().reports_to, None);
}

#[test]
fn a_failed_worker_is_awaited_again_once_continued() {
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    let awaited = harness.transcript().reports_to.clone();
    assert!(awaited.is_some());
    end(&mut harness, turn, "refusal");
    assert_eq!(due(&mut harness, LATER).unwrap().state, WorkerState::Failed);
    assert_eq!(harness.transcript().reports_to, None);
    prompt(&mut harness, 0, "try again");
    assert_eq!(harness.transcript().reports_to, awaited);
}

#[test]
fn a_nested_worker_reports_to_the_chat_that_started_it_not_the_first_one() {
    let mut harness = ready();
    let (root, creator) = (EndpointId::random(), EndpointId::random());
    let parent = Delegation {
        endpoint: root,
        started_ms: 1,
    };
    harness
        .session
        .delegate("Fix the relay", Some(parent), Some(creator.clone()));
    assert_eq!(harness.session.briefs.waiting_creator(), Some(&creator));
}

#[test]
fn a_chat_no_other_chat_started_reports_to_nobody() {
    let mut harness = ready();
    harness.session.delegate("Fix the relay", None, None);
    let turn = prompt(&mut harness, 0, "Fix the relay");
    end(&mut harness, turn, "end_turn");
    assert!(due(&mut harness, MUCH_LATER).is_none());
}

#[test]
fn a_turn_that_starts_at_once_holds_the_report_back() {
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    end(&mut harness, turn, "end_turn");
    let turn = prompt(&mut harness, 0, "and the docs");
    assert!(due(&mut harness, MUCH_LATER).is_none());
    harness.agent_says("Both done.");
    end(&mut harness, turn, "end_turn");
    assert_eq!(due(&mut harness, LATER).unwrap().text, "Both done.");
}

#[test]
fn a_question_nobody_answers_is_reported_and_an_answered_one_is_not() {
    let mut harness = worker();
    prompt(&mut harness, 0, "Fix the relay");
    let permission = ask_permission(&mut harness, 40);
    harness.command(
        0,
        Command::Answer {
            option: "allow".to_owned(),
            permission,
        },
    );
    assert!(due(&mut harness, LATER).is_none());
    ask_permission(&mut harness, 41);
    assert!(due(&mut harness, Duration::ZERO).is_none(), "too soon");
    let sent = due(&mut harness, LATER).unwrap();
    assert_eq!(sent.state, WorkerState::Asking);
    assert_eq!(sent.text, "Run cargo test");
    assert!(due(&mut harness, LATER).is_none(), "once");
}

#[test]
fn a_failed_worker_says_why_and_a_stopped_one_that_it_was() {
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    harness.fail(turn, wire::Error::new(-32000, "out of credit"));
    let sent = due(&mut harness, LATER).unwrap();
    assert_eq!(sent.state, WorkerState::Failed);
    assert!(sent.text.contains("out of credit"), "{}", sent.text);
    // Continued, it still finishes for its parent.
    let turn = prompt(&mut harness, 0, "try again");
    harness.command(0, Command::Cancel);
    end(&mut harness, turn, "cancelled");
    assert_eq!(
        due(&mut harness, LATER).unwrap().state,
        WorkerState::Stopped
    );
}

#[test]
fn an_idle_parent_starts_a_turn_marked_as_another_agents() {
    let mut harness = ready();
    assert_eq!(
        hear(&mut harness, report("Relay", "Fixed.\nTests pass.")),
        None
    );
    let sent = harness.last_request("session/prompt").to_string();
    assert!(sent.contains("The person did not write this"), "{sent}");
    assert!(sent.contains("> Tests pass."), "{sent}");
    let transcript = harness.transcript();
    assert_eq!(transcript.briefs.len(), 1);
    assert_eq!(transcript.briefs[0].from, Some(Agent::Codex));
}

#[test]
fn reports_that_arrive_during_a_turn_go_as_one_prompt() {
    let mut harness = ready();
    let turn = prompt(&mut harness, 0, "delegate it");
    for label in ["One", "Two", "Three"] {
        assert_eq!(hear(&mut harness, report(label, "Done.")), None);
    }
    assert_eq!(harness.transcript().queued.len(), 1);
    end(&mut harness, turn, "end_turn");
    let sent = harness.last_request("session/prompt").to_string();
    for label in ["One", "Two", "Three"] {
        assert!(sent.contains(label), "{sent}");
    }
    assert!(harness.transcript().queued.is_empty());
    assert_eq!(harness.transcript().briefs.len(), 1);
    // The next one does not go into the prompt already sent.
    assert_eq!(hear(&mut harness, report("Four", "Done.")), None);
    assert_eq!(harness.transcript().queued.len(), 1);
}

#[test]
fn a_parent_the_person_stopped_keeps_the_report_held() {
    let mut harness = ready();
    let turn = prompt(&mut harness, 0, "delegate it");
    harness.command(0, Command::Cancel);
    end(&mut harness, turn, "cancelled");
    harness.sent();
    assert_eq!(hear(&mut harness, report("Relay", "Fixed.")), None);
    assert!(harness.transcript().queued[0].held);
    assert!(harness.sent().is_empty(), "nothing starts");
}

#[test]
fn a_settled_parent_is_not_woken() {
    let mut harness = ready();
    let inbox = harness.transcript().inbox.unwrap();
    harness.command(
        0,
        Command::Inbox {
            edit: Edit {
                session: inbox.session,
                revision: inbox.revision,
                action: Action::Settle,
                until_ms: None,
            },
        },
    );
    assert!(harness.transcript().inbox.unwrap().settled);
    harness.sent();
    assert_eq!(
        hear(&mut harness, report("Relay", "Fixed.")),
        Some(Rejection::NotReady)
    );
    assert!(harness.sent().is_empty());
}

#[test]
fn an_older_question_is_still_reported_when_a_newer_one_is_answered() {
    let mut harness = worker();
    prompt(&mut harness, 0, "Fix the relay");
    ask_permission(&mut harness, 40);
    let newer = ask_permission(&mut harness, 41);
    harness.command(
        0,
        Command::Answer {
            option: "allow".to_owned(),
            permission: newer,
        },
    );
    assert_eq!(due(&mut harness, LATER).unwrap().state, WorkerState::Asking);
    assert!(due(&mut harness, LATER).is_none(), "once");
}

#[test]
fn each_of_two_waiting_questions_is_reported() {
    let mut harness = worker();
    prompt(&mut harness, 0, "Fix the relay");
    ask_permission(&mut harness, 40);
    ask_permission(&mut harness, 41);
    for _ in 0..2 {
        assert_eq!(due(&mut harness, LATER).unwrap().state, WorkerState::Asking);
    }
    assert!(due(&mut harness, LATER).is_none());
}

#[test]
fn a_report_a_full_queue_refused_is_taken_once_there_is_room() {
    let mut harness = ready();
    let turn = prompt(&mut harness, 0, "delegate it");
    for index in 0..crate::session::commands::MAX_QUEUED {
        harness.command(
            0,
            Command::Prompt {
                origin: None,
                attachments: Vec::new(),
                text: format!("next {index}"),
            },
        );
    }
    let acks = harness.subscribe(9, false, None);
    let mut tries = 0;
    super::super::briefs::deliver(
        &report("Relay", "Fixed."),
        |_| {},
        |id, command| {
            tries += 1;
            if tries == 2 {
                // One prompt leaves the queue.
                end(&mut harness, turn, "end_turn");
            }
            harness.input(Input::Command {
                command,
                conn: ConnId(9),
                id,
            });
            Ok(drain(&acks)
                .into_iter()
                .find_map(|message| match message {
                    ServerMessage::Ack {
                        id: acked,
                        rejected,
                    } if acked == id => Some(rejected),
                    _ => None,
                })
                .expect("an answer"))
        },
    );
    assert_eq!(tries, 2);
    let queued = &harness.transcript().queued;
    assert!(queued.last().unwrap().text.contains("> Fixed."));
}

#[test]
fn a_report_whose_answer_was_lost_is_sent_again_under_its_id() {
    let mut ids = Vec::new();
    super::super::briefs::deliver(
        &report("Relay", "Fixed."),
        |_| {},
        |id, _| {
            ids.push(id);
            Err(std::io::ErrorKind::TimedOut.into())
        },
    );
    assert_eq!(ids.len(), 3);
    assert!(ids.iter().all(|id| *id == ids[0]));
}

#[test]
fn reports_past_the_mark_limit_are_still_marked_for_every_client() {
    let mut harness = ready();
    let mut client = Transcript::new("Claude");
    let updates = harness.subscribe(5, false, None);
    let mut last = None;
    for index in 0..sheprd_chat_protocol::MAX_BRIEFS + 3 {
        let text = format!("Done {index}.");
        assert_eq!(hear(&mut harness, report("Relay", &text)), None);
        let turn = harness.last_request("session/prompt")["id"]
            .as_i64()
            .unwrap();
        end(&mut harness, turn, "end_turn");
        for message in drain(&updates) {
            match message {
                ServerMessage::Snapshot { cursor, transcript } => {
                    client = *transcript;
                    last = Some(cursor);
                }
                ServerMessage::Change { change, cursor } => {
                    client.apply(&change).unwrap();
                    last = Some(cursor);
                }
                _ => {}
            }
        }
    }
    let transcript = harness.transcript();
    assert_eq!(client.briefs, transcript.briefs);
    assert_eq!(client.entries, transcript.entries);
    let prompts: Vec<_> = transcript
        .entries
        .iter()
        .filter(|entry| matches!(entry.kind, EntryKind::User { .. }))
        .map(|entry| entry.id)
        .collect();
    assert!(transcript.brief(prompts[0]).is_some(), "the first");
    assert!(transcript.brief(*prompts.last().unwrap()).is_some());
    assert_eq!(transcript.briefs.len(), sheprd_chat_protocol::MAX_BRIEFS);
    // A client that saw the last change is up to date.
    let again = drain(&harness.subscribe(6, false, last));
    assert!(
        !again
            .iter()
            .any(|message| matches!(message, ServerMessage::Snapshot { .. }))
    );
}

#[test]
fn a_chat_given_its_task_as_a_prompt_reports_too() {
    let mut harness = ready();
    harness
        .session
        .take_task(Some("Fix the relay".into()), Some(EndpointId::random()));
    let turn = prompt(&mut harness, 0, "Fix the relay\nand test it");
    harness.agent_says("Fixed.");
    end(&mut harness, turn, "end_turn");
    let sent = due(&mut harness, LATER).unwrap();
    assert_eq!(
        (sent.label.as_str(), sent.text.as_str()),
        ("Fix the relay", "Fixed.")
    );
}

#[test]
fn a_chat_with_no_task_or_continued_reports_nothing() {
    let mut harness = ready();
    harness.session.take_task(None, Some(EndpointId::random()));
    assert!(harness.session.briefs.waiting_creator().is_none());
    let mut continued = harness_with(Config {
        load: Some("s1".into()),
        ..config()
    });
    continued
        .session
        .take_task(Some("Fix the relay".into()), Some(EndpointId::random()));
    assert!(continued.session.briefs.waiting_creator().is_none());
}

#[test]
fn a_worker_that_fails_with_its_turn_open_reports_once() {
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    ask_permission(&mut harness, 40);
    harness.session.fail("the agent stopped reading");
    assert!(harness.session.turn.is_some());
    let sent = due(&mut harness, LATER).unwrap();
    assert_eq!(sent.state, WorkerState::Failed);
    assert!(sent.text.contains("stopped reading"), "{}", sent.text);
    // Its turn ending afterwards is the same failure.
    end(&mut harness, turn, "cancelled");
    assert!(due(&mut harness, MUCH_LATER).is_none());
}

/// One finished call, as a bridge reports it.
fn call(harness: &mut Harness, id: &str, kind: &str, title: &str, status: &str) {
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": id, "kind": kind, "title": title,
        "status": status, "locations": [{"path": "/w/relay.rs"}],
    }));
}

/// What the parent's agent reads once a worker that ran `calls` says it is
/// done.
fn heard(calls: &[(&str, &str, &str)]) -> String {
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    for (index, (kind, title, status)) in calls.iter().enumerate() {
        call(&mut harness, &format!("c{index}"), kind, title, status);
    }
    harness.agent_says("Fixed. Tests pass.");
    end(&mut harness, turn, "end_turn");
    let report = due(&mut harness, LATER).unwrap();
    let mut parent = ready();
    assert_eq!(hear(&mut parent, report), None);
    let text = parent
        .transcript()
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            EntryKind::User { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    // Clients still know it for an update, not the person's words.
    assert_eq!(
        sheprd_chat_protocol::Automatic::headline(&text).unwrap(),
        "\u{201c}Fix the relay\u{201d} finished"
    );
    text
}

#[test]
fn a_finished_worker_reports_what_its_checks_prove_whatever_it_says() {
    const EDIT: (&str, &str, &str) = ("edit", "Edit relay.rs", "completed");
    let failed = heard(&[EDIT, ("execute", "`cargo test`", "failed")]);
    assert!(failed.contains("tests failed. Do not count"), "{failed}");
    let passed = heard(&[EDIT, ("execute", "`cargo test`", "completed")]);
    assert!(passed.contains("as it stands: tests passed."), "{passed}");
    assert!(!passed.contains("Do not count"), "{passed}");
    let stale = heard(&[("execute", "`cargo test`", "completed"), EDIT]);
    assert!(stale.contains("none covers the code"), "{stale}");
    let unchecked = heard(&[EDIT]);
    assert!(unchecked.contains("run no check since"), "{unchecked}");
    let read_only = heard(&[("execute", "`ls`", "completed")]);
    assert!(!read_only.contains("Sheprd saw"), "{read_only}");
}

#[test]
fn a_worker_that_asks_or_was_stopped_reports_no_checks() {
    let mut harness = worker();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    call(&mut harness, "c", "edit", "Edit relay.rs", "completed");
    harness.command(0, Command::Cancel);
    end(&mut harness, turn, "cancelled");
    assert_eq!(due(&mut harness, LATER).unwrap().proof, None);
}

#[test]
fn a_report_after_the_person_goes_on_does_not_join_one_a_stop_held() {
    let mut harness = ready();
    let turn = prompt(&mut harness, 0, "Plan it");
    harness.command(0, Command::Cancel);
    end(&mut harness, turn, "cancelled");
    assert_eq!(hear(&mut harness, report("First", "One.")), None);
    assert!(harness.transcript().queued[0].held);
    let turn = prompt(&mut harness, 0, "Go on");
    end(&mut harness, turn, "end_turn");
    assert_eq!(hear(&mut harness, report("Second", "Two.")), None);
    let sent = harness.last_request("session/prompt").to_string();
    assert!(sent.contains("Two.") && !sent.contains("One."), "{sent}");
    assert_eq!(harness.transcript().queued.len(), 1);
}
