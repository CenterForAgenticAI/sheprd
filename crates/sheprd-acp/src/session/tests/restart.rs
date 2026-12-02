//! An agent that exits mid-conversation starts again with the next prompt,
//! continuing its own session.
use super::harnesses::{choosing, rejection, requests};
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
