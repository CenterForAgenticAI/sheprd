use super::harnesses::{launch, rejection, requests, respond_second};
use super::*;

fn model_options(current: &str, choices: &[(&str, &str)]) -> Value {
    let options: Vec<Value> = choices
        .iter()
        .map(|(id, name)| json!({"value": id, "name": name}))
        .collect();
    json!([{
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": current,
        "options": options,
    }])
}

/// A `--choose` chat starting on Gemini with Claude available too.
fn gemini_choosing() -> Harness {
    let mut harness = harness_with(Config {
        agent: "Gemini".into(),
        choices: Some(vec![Agent::Claude, Agent::Gemini]),
        harness: Some(Agent::Gemini),
        ..config()
    });
    harness.session.start();
    let init = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init, json!({"protocolVersion": 1, "agentCapabilities": {}}));
    let new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(
        new,
        json!({
            "sessionId": "g1",
            "configOptions": model_options(
                "gemini-2.5-pro",
                &[
                    ("gemini-2.5-pro", "Gemini 2.5 Pro"),
                    ("gemini-2.5-flash", "Gemini 2.5 Flash"),
                ],
            ),
        }),
    );
    harness
}

fn switch_agent(
    harness: &mut Harness,
    agent: Agent,
    model: Option<&str>,
    when_idle: bool,
) -> (Flow, CommandId) {
    let id = CommandId::random();
    let flow = harness.input(Input::Command {
        command: Command::SwitchAgent {
            agent,
            model: model.map(str::to_owned),
            when_idle,
        },
        conn: ConnId(1),
        id,
    });
    (flow, id)
}

#[test]
fn idle_switch_with_model_applies_model_when_new_agent_opens() {
    let mut harness = gemini_choosing();
    let client = harness.subscribe(1, false, None);
    drain(&client);

    let (flow, id) = switch_agent(&mut harness, Agent::Claude, Some("Claude Opus"), true);
    assert_eq!(
        flow,
        Flow::Launch {
            agent: Agent::Claude,
            harness: HarnessId(1),
            load: None,
        }
    );
    assert_eq!(rejection(&drain(&client), id), None);

    let claude = launch(&mut harness);
    let init = requests(&claude)
        .into_iter()
        .find(|req| req["method"] == "initialize")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    respond_second(
        &mut harness,
        init,
        json!({"protocolVersion": 1, "agentCapabilities": {}}),
    );
    let new = requests(&claude)
        .into_iter()
        .find(|req| req["method"] == "session/new")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    respond_second(
        &mut harness,
        new,
        json!({
            "sessionId": "c1",
            "configOptions": model_options(
                "claude-sonnet-4-6",
                &[
                    ("claude-sonnet-4-6", "Claude Sonnet"),
                    ("claude-opus-4-6", "Claude Opus"),
                ],
            ),
        }),
    );

    let set_option = requests(&claude)
        .into_iter()
        .find(|req| req["method"] == "session/set_config_option")
        .expect("pending model should be sent once the new session opens");
    assert_eq!(set_option["params"]["configId"], "model");
    assert_eq!(set_option["params"]["value"], "claude-opus-4-6");
}

#[test]
fn mid_turn_switch_with_when_idle_runs_after_turn_finishes() {
    let mut harness = gemini_choosing();
    let client = harness.subscribe(1, false, None);
    let turn = prompt(&mut harness, 1, "switch to claude");
    drain(&client);

    // Without when_idle, a running turn still refuses.
    let (flow, refused_id) = switch_agent(&mut harness, Agent::Claude, None, false);
    assert_eq!(flow, Flow::Continue);
    assert_eq!(
        rejection(&drain(&client), refused_id),
        Some(Rejection::AgentFixed)
    );

    // With when_idle, the switch is scheduled and does not kill the turn.
    let (flow, scheduled_id) = switch_agent(&mut harness, Agent::Claude, Some("opus"), true);
    assert_eq!(flow, Flow::Continue);
    assert_eq!(rejection(&drain(&client), scheduled_id), None);
    assert_eq!(harness.transcript().agent, "Gemini");
    assert!(harness.transcript().entries.iter().any(|entry| {
        matches!(
            &entry.kind,
            EntryKind::Notice { text, .. } if text.contains("Will switch to Claude (opus)")
        )
    }));

    // When the turn completes normally, the scheduled switch executes.
    let flow = harness.input(Input::Agent(
        HarnessId(0),
        Inbound::Response {
            id: wire::RequestId::Number(turn),
            result: Ok(json!({"stopReason": "end_turn"})),
        },
    ));
    assert_eq!(
        flow,
        Flow::Launch {
            agent: Agent::Claude,
            harness: HarnessId(1),
            load: None,
        }
    );
    assert_eq!(harness.transcript().agent, "Claude");
    assert_eq!(
        harness
            .transcript()
            .harnesses
            .as_ref()
            .and_then(|h| h.current),
        Some(Agent::Claude)
    );
}

#[test]
fn cancelled_turn_drops_scheduled_switch() {
    let mut harness = gemini_choosing();
    let client = harness.subscribe(1, false, None);
    let turn = prompt(&mut harness, 1, "work");
    drain(&client);

    let (flow, id) = switch_agent(&mut harness, Agent::Claude, None, true);
    assert_eq!(flow, Flow::Continue);
    assert_eq!(rejection(&drain(&client), id), None);

    let flow = harness.input(Input::Agent(
        HarnessId(0),
        Inbound::Response {
            id: wire::RequestId::Number(turn),
            result: Ok(json!({"stopReason": "cancelled"})),
        },
    ));
    assert_eq!(flow, Flow::Continue);
    assert_eq!(harness.transcript().agent, "Gemini");
}

#[test]
fn switching_back_to_current_agent_cancels_pending_switch_and_updates_model() {
    let mut harness = gemini_choosing();
    let client = harness.subscribe(1, false, None);
    let turn = prompt(&mut harness, 1, "work");
    drain(&client);

    let (_, id) = switch_agent(&mut harness, Agent::Claude, None, true);
    assert_eq!(rejection(&drain(&client), id), None);

    // Selecting the current agent with a model cancels the pending switch and
    // sets the model on the running agent.
    let (flow, id) = switch_agent(&mut harness, Agent::Gemini, Some("Gemini 2.5 Flash"), true);
    assert_eq!(flow, Flow::Continue);
    assert_eq!(rejection(&drain(&client), id), None);

    let request = harness.last_request("session/set_config_option");
    assert_eq!(request["params"]["configId"], "model");
    assert_eq!(request["params"]["value"], "gemini-2.5-flash");

    // Finishing the turn stays on Gemini.
    let flow = harness.input(Input::Agent(
        HarnessId(0),
        Inbound::Response {
            id: wire::RequestId::Number(turn),
            result: Ok(json!({"stopReason": "end_turn"})),
        },
    ));
    assert_eq!(flow, Flow::Continue);
    assert_eq!(harness.transcript().agent, "Gemini");
}

#[test]
fn switch_warns_when_requested_model_is_not_offered_by_new_agent() {
    let mut harness = gemini_choosing();
    let client = harness.subscribe(1, false, None);
    drain(&client);

    let (flow, id) = switch_agent(&mut harness, Agent::Claude, Some("no-such-model"), true);
    assert!(matches!(
        flow,
        Flow::Launch {
            agent: Agent::Claude,
            ..
        }
    ));
    assert_eq!(rejection(&drain(&client), id), None);

    let claude = launch(&mut harness);
    let init = requests(&claude)
        .into_iter()
        .find(|req| req["method"] == "initialize")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    respond_second(
        &mut harness,
        init,
        json!({"protocolVersion": 1, "agentCapabilities": {}}),
    );
    let new = requests(&claude)
        .into_iter()
        .find(|req| req["method"] == "session/new")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    respond_second(
        &mut harness,
        new,
        json!({
            "sessionId": "c1",
            "configOptions": model_options("claude-sonnet-4-6", &[("claude-sonnet-4-6", "Sonnet")]),
        }),
    );

    assert!(harness.transcript().entries.iter().any(|entry| {
        matches!(
            &entry.kind,
            EntryKind::Notice {
                level: NoticeLevel::Warning,
                text,
                ..
            } if text.contains("no-such-model")
        )
    }));
}
