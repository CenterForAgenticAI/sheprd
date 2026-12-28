//! A share the daemon announces reaches the agent with the next prompt.

use super::*;

/// Sends a prompt from the terminal, ends its turn, and returns what went
/// to the agent.
fn sent(harness: &mut Harness, text: &str) -> String {
    harness.command(
        0,
        Command::Prompt {
            origin: None,
            text: text.to_owned(),
            attachments: Vec::new(),
        },
    );
    let request = harness.last_request("session/prompt");
    harness.respond(
        request["id"].as_i64().unwrap(),
        json!({"stopReason": "end_turn"}),
    );
    request["params"]["prompt"].to_string()
}

#[test]
fn the_agent_hears_of_shares_until_the_last_ends_or_its_connection_does() {
    let mut harness = ready();
    let _daemon = harness.subscribe(1, false, None);
    let shares = [Uuid::new_v4(), Uuid::new_v4()];
    let set = |share, on, tools| Command::SetShared { share, on, tools };
    assert!(!sent(&mut harness, "one").contains("shared live"));

    harness.command(1, set(shares[0], true, false));
    let note = sent(&mut harness, "two");
    assert!(note.contains("shared live") && !note.contains("Tool output"));
    assert!(!sent(&mut harness, "three").contains("shared live"));

    // Any guest who sees tool calls is one to be careful for.
    harness.command(1, set(shares[1], true, true));
    assert!(sent(&mut harness, "four").contains("Tool output"));
    harness.command(1, set(shares[1], false, true));
    harness.command(1, set(shares[0], false, false));
    assert!(sent(&mut harness, "five").contains("no longer shared"));

    harness.command(1, set(shares[0], true, false));
    assert!(sent(&mut harness, "six").contains("shared live"));
    harness.input(Input::Detach(ConnId(1)));
    assert!(sent(&mut harness, "seven").contains("no longer shared"));
}
