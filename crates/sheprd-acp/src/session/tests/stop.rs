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
        assert!(note.contains("stopped the previous turn"));
        assert!(note.contains("withdrawn"));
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
        assert!(!next.to_string().contains("stopped the previous turn"));
    }
}

#[test]
fn a_stop_waits_through_an_agent_command() {
    let mut h = ready();
    h.update(json!({"sessionUpdate": "available_commands_update",
        "availableCommands": [{"name": "review", "description": "Review"}]}));
    let first = prompt(&mut h, 0, "one");
    h.command(0, Command::Cancel);
    h.respond(first, json!({"stopReason": "cancelled"}));
    send(&mut h, "/review", None);
    let command = h.last_request("session/prompt");
    assert_eq!(command["params"]["prompt"][0]["text"], "/review");
    h.respond(
        command["id"].as_i64().unwrap(),
        json!({"stopReason": "end_turn"}),
    );
    send(&mut h, "two", None);
    let next = h.last_request("session/prompt");
    let blocks = &next["params"]["prompt"];
    assert!(blocks[0]["text"].as_str().unwrap().contains("withdrawn"));
    assert_eq!(blocks[1]["text"], "two");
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
