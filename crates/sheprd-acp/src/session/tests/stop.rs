use super::*;
use sheprd_chat_protocol::{Device, Origin, Via};

fn send(h: &mut Harness, text: &str, origin: Option<Origin>) -> CommandId {
    h.command(
        0,
        Command::Prompt {
            origin,
            text: text.to_owned(),
            attachments: Vec::new(),
        },
    )
}

#[test]
fn a_correction_queued_while_stopping_carries_the_stop_once() {
    for reason in ["cancelled", "end_turn"] {
        let mut h = ready();
        let first = prompt(&mut h, 0, "Allow unsigned commits");
        h.command(0, Command::Cancel);
        let correction = "Stop the commit if nobody answers";
        let phone = Origin::new(Device::PhoneApp, Via::Tailscale);
        send(&mut h, correction, Some(phone));
        h.respond(first, json!({"stopReason": reason}));

        let request = h.last_request("session/prompt");
        let blocks = &request["params"]["prompt"];
        let note = blocks[0]["text"].as_str().unwrap();
        assert!(note.starts_with("<sheprd device=\"phone_app\""));
        assert_eq!(note.contains("last stopped turn"), reason == "cancelled");
        assert_eq!(note.contains("withdrawn"), reason == "cancelled");
        assert!(!note.contains("unsigned commits"));
        assert_eq!(crate::context::split(note), Some((note, "")));
        assert_eq!(blocks[1]["text"], correction);
        assert!(h.transcript().entries.iter().any(|entry| matches!(
            &entry.kind,
            EntryKind::User { text, note: Some(sent), .. } if text == correction && sent == note
        )));

        h.respond(
            request["id"].as_i64().unwrap(),
            json!({"stopReason": "end_turn"}),
        );
        send(&mut h, "Thanks", None);
        let next = h.last_request("session/prompt");
        assert!(!next.to_string().contains("last stopped turn"));
    }
}

#[test]
fn a_correction_cannot_steer_past_a_pending_withdrawal_during_an_agent_command() {
    let mut h = ready();
    h.session.can_steer = true;
    h.update(json!({"sessionUpdate": "available_commands_update",
        "availableCommands": [{"name": "review", "description": "Review"}]}));
    let first = prompt(&mut h, 0, "one");
    h.command(0, Command::Cancel);
    h.respond(first, json!({"stopReason": "cancelled"}));
    send(&mut h, "/review", None);
    let command = h.last_request("session/prompt");
    assert_eq!(command["params"]["prompt"][0]["text"], "/review");
    let id = send(&mut h, "two", None);
    h.command(0, Command::SteerIfReady { id });
    assert!(h.sent().is_empty());
    h.respond(
        command["id"].as_i64().unwrap(),
        json!({"stopReason": "end_turn"}),
    );
    let next = h.last_request("session/prompt");
    let blocks = &next["params"]["prompt"];
    assert!(blocks[0]["text"].as_str().unwrap().contains("withdrawn"));
    assert_eq!(blocks[1]["text"], "two");

    // Once the correction carries the note, it can itself be steered.
    let id = send(&mut h, "three", None);
    h.command(0, Command::SteerIfReady { id });
    assert!(h.transcript().queued[0].steered);
}

#[test]
fn a_prepared_steer_sent_as_the_next_turn_also_carries_the_stop() {
    let mut h = ready();
    h.session.can_steer = true;
    let first = prompt(&mut h, 0, "one");
    let id = send(&mut h, "two", None);
    h.command(0, Command::SendNow { id });
    assert!(h.session.steering.contains_key(&id));
    h.command(0, Command::Cancel);
    h.respond(first, json!({"stopReason": "cancelled"}));
    h.command(0, Command::SendNow { id });
    let next = h.last_request("session/prompt");
    let blocks = &next["params"]["prompt"];
    assert!(blocks[0]["text"].as_str().unwrap().contains("withdrawn"));
    assert_eq!(blocks[1]["text"], "two");
}

#[test]
fn a_correction_cannot_steer_into_the_turn_being_stopped() {
    for interrupt in [false, true] {
        let mut h = ready();
        h.session.can_steer = true;
        let first = prompt(&mut h, 0, "one");
        h.command(0, Command::Cancel);
        h.last_request("session/cancel");
        let id = send(&mut h, "two", None);
        let command = if interrupt {
            Command::SendNow { id }
        } else {
            Command::SteerIfReady { id }
        };
        h.command(0, command);
        assert_eq!(h.session.handled.back().unwrap().1, None);
        assert!(h.sent().is_empty(), "no steer or duplicate cancellation");
        assert!(!h.transcript().queued[0].steered);
        h.respond(first, json!({"stopReason": "cancelled"}));
        let next = h.last_request("session/prompt");
        let blocks = &next["params"]["prompt"];
        assert!(blocks[0]["text"].as_str().unwrap().contains("withdrawn"));
        assert_eq!(blocks[1]["text"], "two");
        assert!(h.transcript().queued.is_empty());
    }
}

#[test]
fn a_stop_follows_the_conversation_across_agent_switches_and_restarts() {
    use super::harnesses::{choosing, set_agent};
    use super::threads::{respond_as, sent_prompt, start};

    for restart in [false, true] {
        let mut h = choosing();
        let first = prompt(&mut h, 1, "stopped request");
        h.command(1, Command::Cancel);
        h.respond(first, json!({"stopReason": "cancelled"}));

        if restart {
            h.input(Input::AgentExited {
                code: Some(143),
                harness: HarnessId(0),
                stderr: Vec::new(),
            });
            h.command(1, Command::Restart);
        } else {
            let (flow, _) = set_agent(&mut h, Agent::Codex);
            assert!(matches!(flow, Flow::Launch { .. }));
        }
        let (outbox, open) = start(&mut h, 1, json!({"loadSession": true}));
        let response = if restart {
            assert_eq!(open["method"], "session/load");
            json!({})
        } else {
            assert_eq!(open["method"], "session/new");
            json!({"sessionId": "c1"})
        };
        respond_as(&mut h, 1, open["id"].as_i64().unwrap(), response);
        let (turn, blocks) = sent_prompt(&mut h, &outbox, "correction");
        assert!(blocks[0].contains("withdrawn"));
        if !restart {
            assert!(blocks[1].contains("stopped request"));
        }
        assert_eq!(blocks.last().unwrap(), "correction");
        respond_as(&mut h, 1, turn, json!({"stopReason": "end_turn"}));
        let (_, next) = sent_prompt(&mut h, &outbox, "again");
        assert!(!next.join("").contains("withdrawn"));
    }
}

#[test]
fn a_conversation_reset_forgets_a_pending_stop() {
    let mut h = ready();
    let first = prompt(&mut h, 0, "one");
    h.command(0, Command::Cancel);
    h.respond(first, json!({"stopReason": "cancelled"}));
    let crate::harness::Out::Session(reset) = crate::harness::reset::reset("s1", None) else {
        panic!("a reset goes to the session");
    };
    h.input(Input::Agent(HarnessId::default(), reset));
    assert!(!h.session.thread.withdrawals.has_history());
    send(&mut h, "two", None);
    let next = h.last_request("session/prompt");
    assert_eq!(next["params"]["prompt"][0]["text"], "two");
}
