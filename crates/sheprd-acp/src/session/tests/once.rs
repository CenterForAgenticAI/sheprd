//! A prompt another agent or model answers once.

use sheprd_chat_protocol::{
    HandedOver, Once, OnceContext, OnceMark, OptionCategory, OptionValue, Origin,
};

use super::harnesses::{rejection, requests, set_agent};
use super::threads::{reply, respond_as, say_as, start};
use super::*;

fn models(current: &str) -> Value {
    json!([{
        "id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": current,
        "options": [
            {"value": "opus", "name": "Opus 5.6 (recommended)"},
            {"value": "sonnet", "name": "Sonnet 5.6"},
        ],
    }])
}

fn opened(session: &str, model: &str) -> Value {
    json!({
        "sessionId": session,
        "configOptions": models(model),
        "modes": {"currentModeId": "plan", "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]},
    })
}

/// An idle Claude chat on Opus, session `s1`, that can switch agents and
/// continue its sessions.
fn chat() -> Harness {
    let mut harness = harness_with(Config {
        choices: Some(vec![Agent::Claude, Agent::Codex]),
        ..config()
    });
    harness.session.start();
    let initialize = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        initialize,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(new, opened("s1", "opus"));
    harness
}

/// [`chat`] once Claude answered "hello" with "Hi there".
fn talked() -> Harness {
    let mut harness = chat();
    let turn = prompt(&mut harness, 1, "hello");
    harness.agent_says("Hi there");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    harness
}

fn sonnet(context: OnceContext) -> Once {
    Once {
        agent: Some(Agent::Claude),
        model: Some("Sonnet 5.6".to_owned()),
        context,
    }
}

fn ask_once(harness: &mut Harness, text: &str, once: Once) -> (Flow, CommandId) {
    let id = CommandId::random();
    let flow = harness.input(Input::Command {
        command: Command::PromptOnce {
            text: text.to_owned(),
            attachments: Vec::new(),
            origin: None,
            once,
            relayed: false,
        },
        conn: ConnId(1),
        id,
    });
    (flow, id)
}

fn ask(harness: &mut Harness, text: &str) {
    harness.command(
        1,
        Command::Prompt {
            text: text.to_owned(),
            attachments: Vec::new(),
            origin: None,
        },
    );
}

fn launches(harness: u64, load: Option<&str>) -> Flow {
    Flow::Launch {
        agent: Agent::Claude,
        harness: HarnessId(harness),
        load: load.map(str::to_owned),
    }
}

/// Opens the session of the agent answering once as `harness`, and takes it
/// to the model it was asked for; returns its outbox and what it then got.
fn answers_as(harness: &mut Harness, agent: u64) -> (Receiver<Vec<u8>>, Vec<Value>) {
    let (outbox, open) = start(harness, agent, json!({"loadSession": true}));
    assert_eq!(open["method"], "session/new");
    respond_as(
        harness,
        agent,
        open["id"].as_i64().unwrap(),
        opened("once", "opus"),
    );
    let set = requests(&outbox);
    assert_eq!(
        set.len(),
        1,
        "nothing goes before the model is set: {set:?}"
    );
    assert_eq!(set[0]["method"], "session/set_config_option");
    assert_eq!(set[0]["params"]["value"], "sonnet");
    respond_as(
        harness,
        agent,
        set[0]["id"].as_i64().unwrap(),
        json!({"configOptions": models("sonnet")}),
    );
    let sent = requests(&outbox);
    (outbox, sent)
}

/// Opens the chat's own session again as `harness`.
fn comes_back(harness: &mut Harness, agent: u64) -> Receiver<Vec<u8>> {
    let (outbox, open) = start(harness, agent, json!({"loadSession": true}));
    assert_eq!(open["method"], "session/load");
    assert_eq!(open["params"]["sessionId"], "s1");
    respond_as(
        harness,
        agent,
        open["id"].as_i64().unwrap(),
        opened("s1", "opus"),
    );
    outbox
}

fn blocks(request: &Value) -> Vec<String> {
    assert_eq!(request["method"], "session/prompt");
    request["params"]["prompt"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn ends_turn(harness: &mut Harness, agent: u64, prompt: &Value) -> Flow {
    harness.input(Input::Agent(
        HarnessId(agent),
        Inbound::Response {
            id: wire::RequestId::Number(prompt["id"].as_i64().unwrap()),
            result: Ok(json!({"stopReason": "end_turn"})),
        },
    ))
}

fn model(harness: &Harness) -> Option<&str> {
    harness.transcript().current_choice(OptionCategory::Model)
}

#[test]
fn another_model_answers_one_prompt_and_the_chat_continues_its_own_session() {
    let mut harness = talked();
    let reported = harness.opened.borrow().len();
    let (flow, _) = ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    assert_eq!(flow, launches(1, None));

    let (_outbox, sent) = answers_as(&mut harness, 1);
    let prompt = blocks(&sent[0]);
    assert!(prompt[0].contains("| User: hello\n| Agent: Hi there\n"));
    assert_eq!(prompt.last().unwrap(), "small thing");
    say_as(&mut harness, 1, "once", reply("Done by Sonnet"));
    let flow = ends_turn(&mut harness, 1, &sent[0]);
    assert_eq!(flow, launches(2, Some("s1")));

    let claude = comes_back(&mut harness, 2);
    assert!(harness.session.once.is_none());
    assert_eq!(harness.transcript().status, Status::Idle);
    assert_eq!(model(&harness), Some("opus"));
    // Whatever restores the chat was only ever told of its own session.
    assert!(harness.switched.borrow().is_empty());
    assert!(
        harness.opened.borrow()[reported..]
            .iter()
            .all(|session| session == "s1")
    );

    ask(&mut harness, "go on");
    let sent = requests(&claude);
    let prompt = blocks(sent.last().unwrap());
    assert!(prompt[0].contains("your earlier session"));
    assert!(prompt[0].contains("| User: small thing\n| Agent: Done by Sonnet\n"));
    assert!(!prompt[0].contains("hello"), "it still has what it said");
}

#[test]
fn dividers_and_footers_name_who_answered() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    let (_outbox, sent) = answers_as(&mut harness, 1);
    say_as(&mut harness, 1, "once", reply("Done"));
    ends_turn(&mut harness, 1, &sent[0]);
    comes_back(&mut harness, 2);

    let shown: Vec<String> = harness
        .transcript()
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::User { text, .. } | EntryKind::Agent { text } => Some(text.clone()),
            EntryKind::Turn(turn) => Some(format!("by {}", turn.model.as_deref()?)),
            EntryKind::Handoff(handoff) => Some(handoff.notice_text()),
            _ => None,
        })
        .collect();
    assert_eq!(
        shown,
        [
            "hello",
            "Hi there",
            "by Opus 5.6",
            "Sonnet 5.6 for one prompt \u{b7} short handoff",
            "small thing",
            "Done",
            "by Sonnet 5.6",
            "Back to Opus 5.6",
        ]
    );
    // Only the dividers say it: no agent was "switched to".
    assert!(harness.notices().is_empty(), "{:?}", harness.notices());
}

#[test]
fn a_prompt_alone_carries_nothing_of_the_conversation() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Prompt));
    let (_outbox, sent) = answers_as(&mut harness, 1);
    assert!(
        blocks(&sent[0])
            .iter()
            .all(|block| !block.contains("Hi there"))
    );
    assert!(matches!(
        harness.handoffs().last(),
        Some(HandedOver {
            kept: 0,
            once: Some(OnceMark::Began {
                context: OnceContext::Prompt,
                ..
            }),
            ..
        })
    ));
}

#[test]
fn a_full_conversation_carries_what_a_short_handoff_leaves_out() {
    let mut harness = chat();
    for index in 0..40 {
        let turn = prompt(&mut harness, 1, &format!("question {index}"));
        harness.agent_says(&format!("answer {index} {}", "x".repeat(3000)));
        harness.respond(turn, json!({"stopReason": "end_turn"}));
    }
    let omitted = |context| {
        let mut thread = harness.session.thread.lend(
            Agent::Claude,
            match context {
                OnceContext::Full => Some(super::super::once::FULL),
                _ => Some(sheprd_chat_protocol::handoff::BUDGET.into()),
            },
        );
        thread
            .opened(
                Agent::Claude,
                false,
                &harness.transcript().entries,
                false,
                &[],
            )
            .unwrap()
            .1
            .omitted
    };
    assert!(omitted(OnceContext::Short) > 0);
    assert_eq!(omitted(OnceContext::Full), 0);
}

#[test]
fn prompts_sent_meanwhile_wait_for_the_chats_own_agent() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    ask(&mut harness, "while it starts");
    let (outbox, sent) = answers_as(&mut harness, 1);
    assert_eq!(blocks(&sent[0]).last().unwrap(), "small thing");
    ask(&mut harness, "while it answers");
    let waiting = harness.transcript().queued.last().unwrap().id;
    harness.command(1, Command::SteerIfReady { id: waiting });
    assert!(requests(&outbox).is_empty());

    ends_turn(&mut harness, 1, &sent[0]);
    let claude = comes_back(&mut harness, 2);
    let sent = requests(&claude);
    assert_eq!(blocks(&sent[0]).last().unwrap(), "while it starts");
}

#[test]
fn a_prompt_for_another_agent_waits_for_the_running_turn() {
    let mut harness = talked();
    let turn = prompt(&mut harness, 1, "long work");
    let (flow, id) = ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    assert_eq!(flow, Flow::Continue);
    assert_eq!(
        harness.transcript().queued[0].once,
        Some(sonnet(OnceContext::Short))
    );
    // Not even asked to does it join this agent's turn.
    harness.command(1, Command::SteerIfReady { id });
    assert!(!harness.transcript().queued[0].steered);

    let flow = harness.input(Input::Agent(
        HarnessId(0),
        Inbound::Response {
            id: wire::RequestId::Number(turn),
            result: Ok(json!({"stopReason": "end_turn"})),
        },
    ));
    assert_eq!(flow, launches(1, None));
}

/// The prompt is held, and the chat has its own agent and model back.
fn held(harness: &mut Harness, agent: u64) {
    let claude = comes_back(harness, agent);
    assert!(harness.session.once.is_none());
    assert_eq!(model(harness), Some("opus"));
    let queued = &harness.transcript().queued;
    assert_eq!(queued.len(), 1);
    assert!(queued[0].held);
    assert_eq!(queued[0].text, "small thing");
    assert!(
        requests(&claude)
            .iter()
            .all(|request| request["method"] != "session/prompt")
    );
    assert!(
        harness.handoffs().is_empty(),
        "no divider without an answer"
    );
}

#[test]
fn a_model_the_agent_does_not_offer_answers_nothing() {
    let mut harness = talked();
    let (_, _) = ask_once(
        &mut harness,
        "small thing",
        Once {
            model: Some("Haiku 9".to_owned()),
            ..sonnet(OnceContext::Short)
        },
    );
    let (outbox, open) = start(&mut harness, 1, json!({"loadSession": true}));
    respond_as(
        &mut harness,
        1,
        open["id"].as_i64().unwrap(),
        opened("once", "opus"),
    );
    assert!(requests(&outbox).is_empty());
    assert!(
        harness
            .notices()
            .iter()
            .any(|(_, text)| text.contains("Haiku 9"))
    );
    held(&mut harness, 2);
}

#[test]
fn a_model_that_was_refused_answers_nothing() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    let (outbox, open) = start(&mut harness, 1, json!({"loadSession": true}));
    respond_as(
        &mut harness,
        1,
        open["id"].as_i64().unwrap(),
        opened("once", "opus"),
    );
    let set = requests(&outbox).remove(0);
    harness.input(Input::Agent(
        HarnessId(1),
        Inbound::Response {
            id: wire::RequestId::Number(set["id"].as_i64().unwrap()),
            result: Err(wire::Error::internal_error()),
        },
    ));
    assert!(requests(&outbox).is_empty());
    held(&mut harness, 2);
}

#[test]
fn an_agent_that_cannot_start_gives_the_chat_back() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    harness.session.launch_failed(&crate::Error::AgentSpawn {
        program: "claude-agent-acp".to_owned(),
        source: std::io::Error::from(std::io::ErrorKind::NotFound),
    });
    // The program is told of no input here: a timer has to come for it.
    let due = harness.session.next_tick().unwrap();
    assert!(due <= std::time::Instant::now());
    harness.session.tick(due);
    assert_eq!(harness.session.take_launch(), Some(launches(2, Some("s1"))));
    held(&mut harness, 2);
}

/// Stop cannot save the hold either, so nothing else would end it.
#[test]
fn a_prompt_that_cannot_be_recorded_as_sent_gives_the_chat_back() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    harness.session.break_turn_store();
    let (_outbox, sent) = answers_as(&mut harness, 1);
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(harness.session.take_launch(), None);
    assert!(!harness.session.lent(), "it is on its way back");
    held(&mut harness, 2);
}

/// The program of a headless chat ends with the chat's agent, not with the
/// one that answers a single prompt.
#[test]
fn a_headless_chat_ends_with_its_own_agent_even_on_its_way_back() {
    let mut harness = talked();
    harness.session.config.exit_with_agent = true;
    let exits = |agent| Input::AgentExited {
        code: Some(1),
        harness: HarnessId(agent),
        stderr: Vec::new(),
    };
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    answers_as(&mut harness, 1);
    assert_eq!(harness.input(exits(1)), launches(2, Some("s1")));
    assert_eq!(harness.input(exits(2)), Flow::Exit);
}

#[test]
fn an_agent_that_exits_while_answering_gives_the_chat_back() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    let (_, _) = answers_as(&mut harness, 1);
    ask(&mut harness, "next");
    let flow = harness.input(Input::AgentExited {
        code: Some(1),
        harness: HarnessId(1),
        stderr: Vec::new(),
    });
    assert_eq!(flow, launches(2, Some("s1")));
    comes_back(&mut harness, 2);
    assert_eq!(model(&harness), Some("opus"));
    // What waited is kept, for the person to send.
    assert_eq!(harness.transcript().queued[0].text, "next");
}

#[test]
fn stopping_it_goes_back_whether_it_started_or_not() {
    for answering in [false, true] {
        let mut harness = talked();
        ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
        let flow = if answering {
            let (_outbox, sent) = answers_as(&mut harness, 1);
            harness.command(1, Command::Cancel);
            harness.input(Input::Agent(
                HarnessId(1),
                Inbound::Response {
                    id: wire::RequestId::Number(sent[0]["id"].as_i64().unwrap()),
                    result: Ok(json!({"stopReason": "cancelled"})),
                },
            ))
        } else {
            harness.input(Input::Command {
                command: Command::Cancel,
                conn: ConnId(1),
                id: CommandId::random(),
            })
        };
        assert_eq!(
            flow,
            launches(2, Some("s1")),
            "answering: {answering}, {:?}",
            harness.transcript().queued
        );
        comes_back(&mut harness, 2);
        assert_eq!(harness.transcript().status, Status::Idle);
    }
}

#[test]
fn the_other_agents_settings_are_not_the_chats_to_change() {
    let mut harness = talked();
    let client = harness.subscribe(1, false, None);
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    answers_as(&mut harness, 1);
    drain(&client);
    let id = CommandId::random();
    harness.input(Input::Command {
        command: Command::SetOption {
            id: "model".to_owned(),
            value: OptionValue::Choice {
                id: "opus".to_owned(),
            },
        },
        conn: ConnId(1),
        id,
    });
    assert_eq!(rejection(&drain(&client), id), Some(Rejection::NotReady));
    let (_, id) = set_agent(&mut harness, Agent::Codex);
    assert_eq!(rejection(&drain(&client), id), Some(Rejection::AgentFixed));
}

#[test]
fn what_cannot_be_answered_once_is_refused_at_once() {
    let mut harness = talked();
    let client = harness.subscribe(1, false, None);
    drain(&client);
    let mut refused = |once: Once| {
        let (flow, id) = ask_once(&mut harness, "small thing", once);
        assert_eq!(flow, Flow::Continue);
        rejection(&drain(&client), id)
    };
    assert_eq!(refused(Once::default()), Some(Rejection::OnceUnavailable));
    assert_eq!(
        refused(Once {
            agent: Some(Agent::Gemini),
            ..Once::default()
        }),
        Some(Rejection::AgentMissing)
    );

    // A chat that keeps the agent it started with.
    let mut fixed = ready();
    let client = fixed.subscribe(1, false, None);
    drain(&client);
    let (_, id) = ask_once(&mut fixed, "small thing", sonnet(OnceContext::Short));
    assert_eq!(
        rejection(&drain(&client), id),
        Some(Rejection::OnceUnavailable)
    );
}

#[test]
fn a_guests_words_never_choose_an_agent() {
    let mut harness = talked();
    let guest = sheprd_chat_protocol::Guest {
        name: "Ada".to_owned(),
        tool: "Slack".to_owned(),
    };
    let result = harness.session.prompt_once(
        CommandId::random(),
        "small thing".to_owned(),
        Vec::new(),
        Some(Origin::guest(guest)),
        sonnet(OnceContext::Short),
    );
    assert_eq!(result, Err(Rejection::GuestOnly));
}

#[test]
fn a_chat_that_could_not_continue_its_session_is_not_lent() {
    let mut harness = harnesses::choosing();
    let turn = prompt(&mut harness, 1, "hello");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    let (flow, _) = ask_once(
        &mut harness,
        "small thing",
        Once {
            agent: Some(Agent::Codex),
            ..Once::default()
        },
    );
    assert_eq!(flow, Flow::Continue);
    assert!(harness.transcript().queued[0].held);
    assert!(
        harness
            .notices()
            .iter()
            .any(|(level, text)| *level == NoticeLevel::Warning && text.contains("held"))
    );
}

#[test]
fn the_first_prompt_of_a_chat_can_be_answered_once() {
    let mut harness = chat();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    let (_outbox, sent) = answers_as(&mut harness, 1);
    say_as(&mut harness, 1, "once", reply("Done by Sonnet"));
    let flow = ends_turn(&mut harness, 1, &sent[0]);
    // Its own session never held a prompt, so there is none to continue.
    assert_eq!(flow, launches(2, None));
    let (claude, open) = start(&mut harness, 2, json!({"loadSession": true}));
    respond_as(
        &mut harness,
        2,
        open["id"].as_i64().unwrap(),
        opened("s2", "opus"),
    );
    ask(&mut harness, "go on");
    let sent = requests(&claude);
    let prompt = blocks(sent.last().unwrap());
    assert!(prompt[0].contains("| User: small thing\n| Agent: Done by Sonnet\n"));
}

#[test]
fn an_agents_own_words_are_marked_as_not_the_persons() {
    let mut harness = talked();
    let result = harness.session.relay_once(
        CommandId::random(),
        "small thing",
        sonnet(OnceContext::Prompt),
    );
    assert_eq!(result, Ok(()));
    let queued = &harness.transcript().queued[0];
    assert_eq!(queued.text, format!("{}\n\nsmall thing", Once::HEADER));
    assert!(queued.once.is_some());
    let empty = harness
        .session
        .relay_once(CommandId::random(), "  ", sonnet(OnceContext::Prompt));
    assert_eq!(empty, Err(Rejection::EmptyPrompt));
}

#[test]
fn a_mode_picked_meanwhile_outlasts_the_other_model() {
    let mut harness = talked();
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    let (_outbox, sent) = answers_as(&mut harness, 1);
    harness.command(
        1,
        Command::SetMode {
            id: "default".to_owned(),
        },
    );
    ends_turn(&mut harness, 1, &sent[0]);
    let lent = harness.session.once.as_ref().unwrap();
    assert_eq!(lent.mode(), Some("default"));
}

/// Picking a mode and sending a one-off prompt right after: the chat is lent
/// only once the mode is set, and goes back to it.
#[test]
fn a_mode_still_being_set_is_waited_for() {
    for confirmed in [true, false] {
        let mut harness = talked();
        harness.command(
            1,
            Command::SetMode {
                id: "default".to_owned(),
            },
        );
        let set = harness.last_request("session/set_mode")["id"]
            .as_i64()
            .unwrap();
        let (flow, _) = ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
        assert_eq!(flow, Flow::Continue);
        assert!(harness.session.once.is_none(), "the mode is not set yet");
        let flow = harness.input(Input::Agent(
            HarnessId(0),
            Inbound::Response {
                id: wire::RequestId::Number(set),
                result: if confirmed {
                    Ok(json!({}))
                } else {
                    Err(wire::Error::internal_error())
                },
            },
        ));
        assert_eq!(flow, launches(1, None));
        let lent = harness.session.once.as_ref().unwrap();
        let kept = if confirmed { "default" } else { "plan" };
        assert_eq!(lent.mode(), Some(kept));
    }
}

#[test]
fn an_agents_own_words_never_lift_the_persons_stop() {
    let id = CommandId::random();
    let once = |relayed| Command::PromptOnce {
        text: "small thing".to_owned(),
        attachments: Vec::new(),
        origin: None,
        once: sonnet(OnceContext::Short),
        relayed,
    };
    assert_eq!(super::super::inbox::prompt_of(id, &once(false)), Some(id));
    assert_eq!(super::super::inbox::prompt_of(id, &once(true)), None);

    let mut harness = talked();
    ask(&mut harness, "work");
    ask(&mut harness, "then this");
    harness.command(1, Command::Cancel);
    assert!(harness.transcript().queued[0].held);
    let refused = harness.session.relay_once(
        CommandId::random(),
        "small thing",
        sonnet(OnceContext::Short),
    );
    assert_eq!(refused, Err(Rejection::StoppedByPerson));
}

#[test]
fn both_agents_hear_that_the_person_stopped_the_last_turn() {
    const STOPPED: &str = "last stopped turn";
    let mut harness = talked();
    let work = prompt(&mut harness, 1, "work");
    harness.command(1, Command::Cancel);
    harness.respond(work, json!({"stopReason": "cancelled"}));
    ask_once(&mut harness, "small thing", sonnet(OnceContext::Short));
    let (_outbox, sent) = answers_as(&mut harness, 1);
    assert!(sent[0].to_string().contains(STOPPED));
    ends_turn(&mut harness, 1, &sent[0]);
    // A chat lost here still has its own agent to tell.
    assert!(harness.session.thread.withdrawals.pending);
    let claude = comes_back(&mut harness, 2);
    assert!(harness.session.thread.withdrawals.pending);
    ask(&mut harness, "go on");
    let sent = requests(&claude);
    let first = sent.last().unwrap();
    assert!(blocks(first).join("\n").contains(STOPPED));
    ends_turn(&mut harness, 2, first);
    assert!(!harness.session.thread.withdrawals.pending);
    ask(&mut harness, "thanks");
    let sent = requests(&claude);
    assert!(!sent.last().unwrap().to_string().contains(STOPPED));
}

/// Going back would start the chat's own agent, which no one may but the
/// person once Sheprd stopped the chat.
#[test]
fn time_that_ends_during_a_lent_prompt_starts_no_agent() {
    use std::time::{Duration, Instant};
    let mut h = talked();
    let (seconds, loosen) = (Some(3600), true);
    h.command(1, Command::SetTimeLimit { seconds, loosen });
    let (flow, _) = ask_once(&mut h, "second opinion?", sonnet(OnceContext::Prompt));
    assert_eq!(flow, launches(1, None));
    let (_outbox, sent) = answers_as(&mut h, 1);
    let turn = sent[0]["id"].as_i64().unwrap();
    let end = Instant::now() + Duration::from_secs(3600);
    h.session.tick(end);
    respond_as(&mut h, 1, turn, json!({"stopReason": "cancelled"}));
    assert_eq!(h.session.take_launch(), None, "the agent is not gone yet");
    h.session.tick(end);
    assert!(h.session.take_kill());
    let gone = Input::AgentExited {
        code: None,
        harness: HarnessId(1),
        stderr: vec![],
    };
    assert_eq!(h.input(gone), Flow::Continue);
    h.session.tick(end);
    assert_eq!(h.session.take_launch(), None);
    assert!(
        h.session
            .next_tick()
            .is_none_or(|next| next > end - Duration::from_secs(3590))
    );
    assert!(h.transcript().time_limit.unwrap().reached);

    // The person goes on, with the chat's own agent and its session.
    let back = h.input(Input::Command {
        command: Command::Prompt {
            text: "go on".to_owned(),
            attachments: vec![],
            origin: Some(Origin::new(
                sheprd_chat_protocol::Device::Desktop,
                sheprd_chat_protocol::Via::Local,
            )),
        },
        conn: ConnId(1),
        id: CommandId::random(),
    });
    assert_eq!(back, launches(2, Some("s1")));
    assert_eq!(h.transcript().time_limit, None);
    let outbox = comes_back(&mut h, 2);
    let sent = requests(&outbox);
    assert_eq!(blocks(sent.last().unwrap()).last().unwrap(), "go on");
}

#[test]
fn only_the_persons_own_one_off_prompt_lifts_a_reached_limit() {
    use sheprd_chat_protocol::{Device, Via};
    use std::time::{Duration, Instant};
    let mut h = talked();
    let (seconds, loosen) = (Some(60), true);
    h.command(1, Command::SetTimeLimit { seconds, loosen });
    h.session.tick(Instant::now() + Duration::from_secs(61));
    for (relayed, origin) in [
        (true, Some(Origin::new(Device::Desktop, Via::Local))),
        (false, None),
        (false, Some(Origin::new(Device::Desktop, Via::Local))),
    ] {
        assert!(h.transcript().time_limit.unwrap().reached);
        let (text, attachments) = ("small thing".to_owned(), vec![]);
        let once = sonnet(OnceContext::Short);
        let command = Command::PromptOnce {
            text,
            attachments,
            origin,
            once,
            relayed,
        };
        h.command(1, command);
    }
    assert_eq!(h.transcript().time_limit, None);
}
