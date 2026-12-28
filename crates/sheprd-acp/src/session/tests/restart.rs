//! An agent that exits mid-conversation starts again with the next prompt,
//! continuing its own session.
use super::harnesses::{choosing, launch, rejection, requests};
use super::threads::{respond_as, start};
use super::*;

fn exit(harness: &mut Harness, code: i32) {
    harness.input(Input::AgentExited {
        code: Some(code),
        harness: HarnessId(0),
        stderr: Vec::new(),
    });
}

fn send(harness: &mut Harness, text: &str) -> (Flow, CommandId) {
    let id = CommandId::random();
    let flow = harness.input(Input::Command {
        command: Command::Prompt {
            origin: None,
            text: text.to_owned(),
            attachments: Vec::new(),
        },
        conn: ConnId(1),
        id,
    });
    (flow, id)
}

#[test]
fn a_prompt_starts_an_exited_agent_again_in_its_own_session() {
    let mut harness = choosing();
    let turn = prompt(&mut harness, 1, "hello");
    harness.agent_says("Hi there");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    exit(&mut harness, 143);
    let Status::Exited { restarts, .. } = &harness.transcript().status else {
        panic!("the agent exited");
    };
    assert!(restarts);
    assert!(harness.transcript().status.accepts_prompts());

    let client = harness.subscribe(1, false, None);
    let (flow, id) = send(&mut harness, "keep going");
    assert_eq!(rejection(&drain(&client), id), None);
    assert_eq!(
        flow,
        Flow::Launch {
            agent: Agent::Claude,
            harness: HarnessId(1),
            load: Some("s1".to_owned()),
        }
    );
    // The conversation stays, and the prompt waits for the agent.
    assert_eq!(harness.transcript().status, Status::Starting);
    assert!(
        harness
            .transcript()
            .entries
            .iter()
            .any(|entry| matches!(&entry.kind, EntryKind::User { text, .. } if text == "hello"))
    );
    assert_eq!(harness.transcript().queued.len(), 1);
    assert!(
        harness
            .notices()
            .iter()
            .any(|(_, text)| text == "Starting Claude again.")
    );

    let (claude, open) = start(&mut harness, 1, json!({"loadSession": true}));
    assert_eq!(open["method"], "session/load");
    assert_eq!(open["params"]["sessionId"], "s1");
    respond_as(&mut harness, 1, open["id"].as_i64().unwrap(), json!({}));
    let sent: Vec<Value> = requests(&claude)
        .into_iter()
        .filter(|request| request["method"] == "session/prompt")
        .collect();
    assert_eq!(sent.len(), 1);
    let blocks = sent[0]["params"]["prompt"].as_array().unwrap();
    // Its own session already holds the conversation: no handoff.
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["text"], "keep going");
    // It continued its session rather than taking over from itself.
    assert!(harness.handoffs().is_empty());
}

#[test]
fn a_sharing_note_that_failed_to_send_goes_to_the_agent_started_again() {
    let mut harness = choosing();
    let turn = prompt(&mut harness, 0, "hello");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    let _daemon = harness.subscribe(1, false, None);
    harness.command(
        1,
        Command::SetShared {
            share: Uuid::new_v4(),
            on: true,
            tools: true,
        },
    );

    // The agent stops reading as the prompt is written to it.
    harness.agent = bounded(1).1;
    send(&mut harness, "lost");
    assert!(matches!(harness.transcript().status, Status::Failed { .. }));

    harness.command(1, Command::Restart);
    send(&mut harness, "keep going");
    let (claude, open) = start(&mut harness, 1, json!({"loadSession": true}));
    respond_as(&mut harness, 1, open["id"].as_i64().unwrap(), json!({}));
    let next = requests(&claude)
        .into_iter()
        .find(|request| request["method"] == "session/prompt")
        .unwrap()["params"]["prompt"]
        .to_string();
    assert!(
        next.contains("keep going") && next.contains("shared live"),
        "{next}"
    );
}

#[test]
fn an_agent_the_chat_cannot_start_again_stays_closed() {
    // A chat without a built-in agent to start, and a headless one, which
    // ends with its agent.
    for config in [
        config(),
        Config {
            choices: Some(vec![Agent::Claude]),
            exit_with_agent: true,
            ..config()
        },
    ] {
        let mut harness = harness_with(config);
        harness.session.start();
        exit(&mut harness, 1);
        let Status::Exited { restarts, .. } = &harness.transcript().status else {
            panic!("the agent exited");
        };
        assert!(!restarts);
        let client = harness.subscribe(1, false, None);
        let (flow, id) = send(&mut harness, "keep going");
        assert_ne!(
            flow,
            Flow::Launch {
                agent: Agent::Claude,
                harness: HarnessId(1),
                load: None,
            }
        );
        assert_eq!(
            rejection(&drain(&client), id),
            Some(Rejection::NotReady),
            "a closed chat refuses the prompt"
        );
    }
}

#[test]
fn an_agent_that_exits_before_its_session_opens_continues_the_one_asked_for() {
    let mut harness = harness_with(Config {
        agent: "My Claude".to_owned(),
        choices: Some(vec![Agent::Claude, Agent::Codex]),
        load: Some("old".to_owned()),
        require_load: true,
        ..config()
    });
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    harness.last_request("session/load");
    exit(&mut harness, 143);

    let (flow, _) = send(&mut harness, "keep going");
    assert_eq!(
        flow,
        Flow::Launch {
            agent: Agent::Claude,
            harness: HarnessId(1),
            load: Some("old".to_owned()),
        }
    );
    // The same agent, under the name it was given: nothing records a switch.
    assert!(harness.switched.borrow().is_empty());
    assert_eq!(harness.transcript().agent, "My Claude");
    assert!(
        harness
            .notices()
            .iter()
            .any(|(_, text)| text == "Starting My Claude again.")
    );

    // It still may only continue that session, never replace it.
    let claude = launch(&mut harness);
    let initialize = requests(&claude)[0]["id"].as_i64().unwrap();
    respond_as(
        &mut harness,
        1,
        initialize,
        json!({"protocolVersion": 1, "agentCapabilities": {}}),
    );
    assert!(requests(&claude).is_empty());
    assert!(matches!(harness.transcript().status, Status::Failed { .. }));
}

#[test]
fn history_replayed_before_an_exit_is_replayed_once() {
    let mut harness = harness_with(Config {
        choices: Some(vec![Agent::Claude, Agent::Codex]),
        load: Some("old".to_owned()),
        ..config()
    });
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    harness.last_request("session/load");
    let user = json!({"sessionUpdate": "user_message_chunk",
        "content": {"type": "text", "text": "earlier question"}});
    harness.input(Input::Agent(
        HarnessId(0),
        Inbound::Notification {
            method: "session/update".to_owned(),
            params: json!({"sessionId": "old", "update": user}),
        },
    ));
    let replayed = |harness: &Harness| {
        harness
            .transcript()
            .entries
            .iter()
            .filter(|entry| {
                matches!(&entry.kind, EntryKind::User { text, .. } if text == "earlier question")
            })
            .count()
    };
    assert_eq!(replayed(&harness), 1);
    exit(&mut harness, 143);

    send(&mut harness, "keep going");
    // What it replayed goes, to come again with the load; the chat's own
    // notices stay.
    assert_eq!(replayed(&harness), 0);
    assert!(
        harness
            .notices()
            .iter()
            .any(|(_, text)| text.starts_with("Claude exited with status 143."))
    );
    let (_claude, open) = start(&mut harness, 1, json!({"loadSession": true}));
    assert_eq!(open["method"], "session/load");
    assert_eq!(open["params"]["sessionId"], "old");
    harness.input(Input::Agent(
        HarnessId(1),
        Inbound::Notification {
            method: "session/update".to_owned(),
            params: json!({"sessionId": "old", "update": user}),
        },
    ));
    respond_as(&mut harness, 1, open["id"].as_i64().unwrap(), json!({}));
    assert_eq!(replayed(&harness), 1);
}

fn ask_restart(harness: &mut Harness) -> (Flow, CommandId) {
    let id = CommandId::random();
    let flow = harness.input(Input::Command {
        command: Command::Restart,
        conn: ConnId(1),
        id,
    });
    (flow, id)
}

#[test]
fn a_failed_agent_starts_again_when_asked() {
    let mut harness = harness_with(Config {
        choices: Some(vec![Agent::Claude, Agent::Codex]),
        ..config()
    });
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.fail(id, wire::Error::internal_error());
    assert!(matches!(
        harness.transcript().status,
        Status::Failed { restarts: true, .. }
    ));
    let client = harness.subscribe(1, false, None);
    let (flow, id) = ask_restart(&mut harness);
    assert_eq!(rejection(&drain(&client), id), None);
    assert!(matches!(
        flow,
        Flow::Launch {
            agent: Agent::Claude,
            ..
        }
    ));
    assert_eq!(harness.transcript().status, Status::Starting);

    // A second tap finds it starting already.
    let (_, id) = ask_restart(&mut harness);
    assert_eq!(rejection(&drain(&client), id), Some(Rejection::NotReady));
}

#[test]
fn a_restart_the_chat_cannot_do_is_refused_and_never_offered() {
    let mut harness = harness_with(config());
    harness.session.start();
    let id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.fail(id, wire::Error::internal_error());
    assert!(matches!(
        harness.transcript().status,
        Status::Failed {
            restarts: false,
            ..
        }
    ));
    let client = harness.subscribe(1, false, None);
    let (_, id) = ask_restart(&mut harness);
    assert_eq!(rejection(&drain(&client), id), Some(Rejection::Unsupported));
}
