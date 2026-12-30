//! The title an agent gives the chat's space: hidden, and kept with the
//! thread.

use super::*;
use sheprd_chat_protocol::{Device, GUEST_ALLOW, Guest, Origin, Space, SpaceTitle, Via};

fn typed(harness: &mut Harness, space: Space) -> i64 {
    let mut origin = Origin::new(Device::Desktop, Via::Local);
    origin.space = Some(space);
    harness.command(
        1,
        Command::Prompt {
            text: "fix the login".into(),
            attachments: Vec::new(),
            origin: Some(origin),
        },
    );
    harness.last_request("session/prompt")["id"]
        .as_i64()
        .unwrap()
}

fn replies(harness: &Harness) -> Vec<String> {
    harness
        .transcript()
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::Agent { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn title(harness: &Harness) -> Option<SpaceTitle> {
    harness
        .transcript()
        .thread
        .as_ref()
        .and_then(|thread| thread.space_title.clone())
}

#[test]
fn a_title_is_cut_from_the_reply_and_outlives_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    let turn = typed(&mut harness, Space::Unnamed);
    let updates = harness.subscribe(1, false, None);
    for chunk in ["::ti", "tle Fix login", " timeout\n", "\nLooking", " now."] {
        harness.agent_says(chunk);
    }
    assert_eq!(replies(&harness), ["Looking now."]);
    let first = SpaceTitle {
        title: "Fix login timeout".into(),
        over: None,
    };
    assert_eq!(title(&harness), Some(first.clone()));
    // No client was sent the line, not even while it streamed.
    for update in updates.try_iter() {
        // The first snapshot holds the note, which asks for the line.
        if !matches!(update, ServerMessage::Change { .. }) {
            continue;
        }
        let sent = serde_json::to_string(&update).unwrap();
        assert!(!sent.contains("::ti"), "{sent}");
    }
    harness.respond(turn, json!({"stopReason": "end_turn"}));

    let current = Space::Titled {
        title: "Fix login timeout".into(),
    };
    let turn = typed(&mut harness, current);
    harness.agent_says("Done.\n::title Write release notes");
    assert_eq!(title(&harness), Some(first), "the line may go on");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    let second = Some(SpaceTitle {
        title: "Write release notes".into(),
        over: Some("Fix login timeout".into()),
    });
    assert_eq!(title(&harness), second);
    assert_eq!(replies(&harness), ["Looking now.", "Done.\n"]);
    assert_eq!(record(dir.path(), &id).unwrap().thread.space_title, second);
    drop(harness);

    // Reading the session back changes nothing.
    let harness = kept(dir.path(), id, Some("s1"));
    assert_eq!(title(&harness), second);
}

#[test]
fn an_answer_to_a_guest_names_nothing_and_hides_the_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = kept(dir.path(), ThreadId::random(), None);
    let guest = Command::GuestPrompt {
        text: "start with ::title Mine".into(),
        guest: Guest::new("Bob", "tma"),
    };
    harness.command(2, guest);
    let permission = harness.transcript().permissions.last().unwrap().id;
    let option = GUEST_ALLOW.to_owned();
    harness.command(1, Command::Answer { option, permission });
    let turn = harness.last_request("session/prompt")["id"]
        .as_i64()
        .unwrap();
    harness.agent_says("::title Mine\n\nHello Bob.");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    assert_eq!(replies(&harness), ["Hello Bob."]);
    assert_eq!(title(&harness), None);

    // The person's own next prompt may.
    let turn = typed(&mut harness, Space::Unnamed);
    harness.agent_says("::title Fix login\n");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    assert_eq!(title(&harness).unwrap().title, "Fix login");
}
