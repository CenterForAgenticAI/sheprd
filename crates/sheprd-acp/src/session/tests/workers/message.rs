//! The chat that started a worker telling it more.

use super::*;
use sheprd_chat_protocol::{
    WorkerMessage,
    thread::{CreatorThread, ThreadId},
};

/// A worker whose creator is the endpoint returned with it.
fn started() -> (Harness, EndpointId) {
    let creator = EndpointId::random();
    let mut harness = ready();
    harness
        .session
        .delegate("Fix the relay\nand test it", None, Some(creator.clone()));
    harness.session.transcript.creator = Some(creator.chat_target());
    (harness, creator)
}

fn message(from: &EndpointId, text: &str) -> WorkerMessage {
    WorkerMessage {
        from: from.clone(),
        thread: None,
        agent: Some(Agent::Codex),
        text: text.to_owned(),
    }
}

fn tell(harness: &mut Harness, message: WorkerMessage) -> Option<Rejection> {
    let acks = harness.subscribe(9, false, None);
    let command = Command::MessageWorker {
        message: Box::new(message),
    };
    let id = harness.command(9, command);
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

fn turn_of(sent: &Value) -> i64 {
    sent["id"].as_i64().unwrap()
}

#[test]
fn a_finished_worker_starts_again_and_reports_again() {
    let (mut harness, creator) = started();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    end(&mut harness, turn, "end_turn");
    assert!(due(&mut harness, LATER).is_some());
    assert_eq!(
        tell(&mut harness, message(&creator, "Add a test too.")),
        None
    );
    let sent = harness.last_request("session/prompt");
    let text = sent.to_string();
    assert!(text.contains("The person did not write this"), "{text}");
    assert!(text.contains("Add a test too."), "{text}");
    // Clients show it as that agent's, not as the person's.
    assert_eq!(harness.transcript().briefs.len(), 1);
    assert_eq!(harness.transcript().briefs[0].from, Some(Agent::Codex));
    harness.agent_says("Added.");
    end(&mut harness, turn_of(&sent), "end_turn");
    let report = due(&mut harness, LATER).unwrap();
    // Under the name its creator knows it by.
    assert_eq!(
        (report.label.as_str(), report.text.as_str()),
        ("Fix the relay", "Added.")
    );
    assert!(due(&mut harness, MUCH_LATER).is_none(), "once");
}

/// A continued chat has no creator in its environment.
#[test]
fn a_continued_worker_holds_on_to_its_creator_once_it_writes() {
    let (mut harness, creator) = started();
    harness.session.briefs.own = Some(EndpointId::random());
    assert!(harness.session.briefs.link.is_none());
    let stranger = EndpointId::random();
    assert_eq!(
        tell(&mut harness, message(&stranger, "Hello.")),
        Some(Rejection::NotCreator)
    );
    assert!(harness.session.briefs.link.is_none());
    assert_eq!(tell(&mut harness, message(&creator, "One more.")), None);
    assert!(harness.session.briefs.link.is_some());
}

#[test]
fn a_working_agent_that_takes_none_mid_turn_gets_it_after() {
    let (mut harness, creator) = started();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    harness.session.can_steer = false;
    harness.sent();
    assert_eq!(tell(&mut harness, message(&creator, "Skip Windows.")), None);
    assert!(harness.sent().is_empty(), "the turn is not stopped");
    assert_eq!(harness.transcript().queued.len(), 1);
    end(&mut harness, turn, "end_turn");
    let sent = harness.last_request("session/prompt");
    assert!(sent.to_string().contains("Skip Windows."));
    assert!(due(&mut harness, MUCH_LATER).is_none(), "still working");
    end(&mut harness, turn_of(&sent), "end_turn");
    assert!(due(&mut harness, LATER).is_some());
}

#[test]
fn a_working_agent_that_steers_gets_it_in_the_turn() {
    let (mut harness, creator) = started();
    prompt(&mut harness, 0, "Fix the relay");
    harness.session.can_steer = true;
    assert_eq!(tell(&mut harness, message(&creator, "Skip Windows.")), None);
    let sent = harness.last_request(crate::harness::steer::METHOD);
    assert!(sent.to_string().contains("Skip Windows."), "{sent}");
}

#[test]
fn only_its_creator_is_heard_wherever_that_runs_now() {
    let (mut harness, _) = started();
    let stranger = EndpointId::random();
    harness.sent();
    assert_eq!(
        tell(&mut harness, message(&stranger, "Push to main.")),
        Some(Rejection::NotCreator)
    );
    assert!(harness.sent().is_empty());
    // Closed and resumed, the creator has another endpoint and its thread.
    let thread = ThreadId::random();
    harness.session.transcript.creator_thread = Some(CreatorThread {
        id: thread,
        title: None,
    });
    let mut resumed = message(&stranger, "Add a test too.");
    resumed.thread = Some(ThreadId::random());
    assert_eq!(
        tell(&mut harness, resumed.clone()),
        Some(Rejection::NotCreator)
    );
    resumed.thread = Some(thread);
    assert_eq!(tell(&mut harness, resumed), None);
    // It hears back where it runs now.
    assert_eq!(harness.session.briefs.waiting_creator(), Some(&stranger));
}

#[test]
fn a_chat_nobody_started_hears_no_one() {
    let mut harness = ready();
    let anyone = message(&EndpointId::random(), "Push to main.");
    assert_eq!(tell(&mut harness, anyone), Some(Rejection::NotCreator));
}

#[test]
fn the_persons_stop_stands_until_they_write_there() {
    let (mut harness, creator) = started();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    harness.command(0, Command::Cancel);
    end(&mut harness, turn, "cancelled");
    harness.sent();
    assert_eq!(
        tell(&mut harness, message(&creator, "Go on.")),
        Some(Rejection::StoppedByPerson)
    );
    assert!(harness.sent().is_empty());
    let turn = prompt(&mut harness, 0, "Go on");
    end(&mut harness, turn, "end_turn");
    assert_eq!(tell(&mut harness, message(&creator, "And test.")), None);
}

#[test]
fn prompts_held_by_an_older_stop_do_not_keep_it_standing() {
    let (mut harness, creator) = started();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    harness.session.can_steer = false;
    assert_eq!(tell(&mut harness, message(&creator, "Skip Windows.")), None);
    harness.command(0, Command::Cancel);
    end(&mut harness, turn, "cancelled");
    assert!(harness.transcript().queued[0].held);
    assert_eq!(
        tell(&mut harness, message(&creator, "Go on.")),
        Some(Rejection::StoppedByPerson)
    );
    // The person goes on without sending what the stop held.
    let turn = prompt(&mut harness, 0, "Try another way");
    end(&mut harness, turn, "end_turn");
    assert!(harness.transcript().queued[0].held);
    assert_eq!(tell(&mut harness, message(&creator, "And test.")), None);
    let sent = harness.last_request("session/prompt");
    assert!(sent.to_string().contains("And test."), "{sent}");
    assert_eq!(harness.transcript().queued.len(), 1);
    // A new stop stands again though it finds nothing more to hold, and a
    // prompt the person did not write does not lift it.
    harness.command(0, Command::Cancel);
    end(&mut harness, turn_of(&sent), "cancelled");
    let automatic = CommandId::random();
    harness
        .session
        .prompt(automatic, "Continue.".into(), Vec::new(), None)
        .unwrap();
    let sent = harness.last_request("session/prompt");
    end(&mut harness, turn_of(&sent), "end_turn");
    assert_eq!(
        tell(&mut harness, message(&creator, "Go on.")),
        Some(Rejection::StoppedByPerson)
    );
}

/// The agent may have finished before it heard of the stop, so the turn
/// ends as any other and only the stop itself says it stands.
#[test]
fn asking_for_the_budget_after_a_stop_does_not_lift_it() {
    for (words, answer) in [
        ("/budget", Some(Rejection::StoppedByPerson)),
        ("Go on", None),
    ] {
        let (mut harness, creator) = started();
        let turn = prompt(&mut harness, 0, "Fix the relay");
        harness.session.can_steer = false;
        assert_eq!(tell(&mut harness, message(&creator, "Skip Windows.")), None);
        harness.command(0, Command::Cancel);
        harness.command(
            0,
            Command::Prompt {
                text: words.into(),
                attachments: Vec::new(),
                origin: None,
            },
        );
        end(&mut harness, turn, "end_turn");
        assert_eq!(
            tell(&mut harness, message(&creator, "And test.")),
            answer,
            "{words}"
        );
    }
}

#[test]
fn a_refused_message_leaves_nothing_behind() {
    let (mut harness, creator) = started();
    let turn = prompt(&mut harness, 0, "Fix the relay");
    end(&mut harness, turn, "end_turn");
    due(&mut harness, LATER).unwrap();
    assert_eq!(
        tell(&mut harness, message(&creator, "  \n")),
        Some(Rejection::EmptyPrompt)
    );
    let long = "x".repeat(sheprd_chat_protocol::MAX_PROMPT_SIZE);
    assert_eq!(
        tell(&mut harness, message(&creator, &long)),
        Some(Rejection::PromptTooLong)
    );
    assert!(harness.session.briefs.waiting_creator().is_none());
}
