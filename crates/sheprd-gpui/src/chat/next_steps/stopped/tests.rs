use super::*;
use sheprd_chat_protocol::{Entry, Guest, TurnSummary};

fn user(id: u64, text: &str, files: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files,
            note: Some("private context".into()),
            guest: None,
        },
    }
}

fn turn(id: u64, end: TurnEnd) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Turn(TurnSummary {
            end,
            patch: None,
            duration_ms: 500,
            ended_ms: None,
            model: None,
            tokens: None,
        }),
    }
}

#[test]
fn only_the_latest_cancelled_turn_can_restore_its_text() {
    let mut chat = Transcript::new("Claude");
    chat.entries = vec![
        user(1, "Earlier", 0),
        user(2, "Fix 🦀\nthen test\n📎 test.png", 1),
        Entry {
            id: EntryId(3),
            kind: EntryKind::Agent {
                text: "Starting".into(),
            },
        },
        turn(4, TurnEnd::Cancelled),
    ];
    assert_eq!(prompt(&chat, EntryId(4)), Some("Fix 🦀\nthen test"));
    assert_eq!(prompt(&chat, EntryId(1)), None);
    chat.entries.push(user(5, "New", 0));
    assert_eq!(prompt(&chat, EntryId(4)), None);
    chat.entries.push(turn(6, TurnEnd::Done));
    assert_eq!(prompt(&chat, EntryId(6)), None);
}

#[test]
fn never_fall_back_to_an_unrelated_message() {
    let mut guest = user(2, "Guest", 0);
    if let EntryKind::User { guest, .. } = &mut guest.kind {
        *guest = Some(Guest::new("Sam", "test"));
    }
    for other in [
        guest,
        user(
            2,
            &format!(
                "{}\n\nCPU load is now 31%, averaged over 30 seconds: below the 40% this chat waited for.",
                Automatic::Cpu.header()
            ),
            0,
        ),
        user(2, "📎 test.png", usize::MAX),
        turn(2, TurnEnd::Done),
    ] {
        let mut chat = Transcript::new("Claude");
        chat.entries = vec![user(1, "Earlier", 0), other, turn(3, TurnEnd::Cancelled)];
        assert_eq!(prompt(&chat, EntryId(3)), None);
    }
}

#[test]
fn an_update_prefix_in_an_ordinary_prompt_does_not_hide_edit() {
    let text = "Automatic update from Sheprd? Fix the parser";
    let mut chat = Transcript::new("Claude");
    chat.entries = vec![user(1, text, 0), turn(2, TurnEnd::Cancelled)];
    assert_eq!(prompt(&chat, EntryId(2)), Some(text));
}
