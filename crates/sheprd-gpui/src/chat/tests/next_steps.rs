use crate::chat::next_steps::{Chip, chips, offer, steps};
use sheprd_chat_protocol::{Entry, EntryId, EntryKind, Status, Transcript};
use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};

fn agent(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

fn idle(entries: Vec<Entry>) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = entries;
    transcript
}

#[test]
fn a_reply_offers_up_to_three_suggestions_main_first() {
    assert_eq!(steps("Done.\n::next Commit"), ["Commit"]);
    assert_eq!(
        steps("Done.\n::next Commit\n::next Run it\n::next Port it\n::next Ship"),
        ["Commit", "Run it", "Port it"]
    );
    assert_eq!(steps("```\n::next Commit\n```\n::next Run it"), ["Run it"]);
    assert!(steps("Nothing to suggest.").is_empty());
    // A fence opened beside a bubble's effect name holds code too.
    assert_eq!(
        steps(":::slam ```text\n::next Example\n```\n:::\n::next Commit"),
        ["Commit"]
    );
}

#[test]
fn only_the_last_reply_of_a_finished_turn_offers_them() {
    let reply = agent(2, "Done.\n::next Commit\n::next Run it");
    let offered = offer(&idle(vec![reply.clone()]), None).expect("offered");
    assert_eq!((offered.entry, offered.steps.len()), (EntryId(2), 2));
    // Dismissed, or answered since, it offers nothing.
    assert_eq!(offer(&idle(vec![reply.clone()]), Some(EntryId(2))), None);
    let answered = Entry {
        id: EntryId(3),
        kind: EntryKind::User {
            text: "commit".into(),
            files: 0,
            note: None,
            guest: None,
        },
    };
    assert_eq!(offer(&idle(vec![reply.clone(), answered]), None), None);
    // Nor while the agent works.
    let mut working = idle(vec![reply]);
    working.status = Status::Working;
    assert_eq!(offer(&working, None), None);
}

fn ship() -> TextShortcuts {
    TextShortcuts::new(
        [TextShortcut {
            id: "ship".into(),
            title: "Ship it".into(),
            text: "Commit, push, and open a PR".into(),
            uses: 0,
            pinned: false,
        }],
        1,
    )
}

#[test]
fn a_suggested_shortcut_shows_its_title_and_sends_its_text() {
    let steps = steps("Done.\n::next shortcut:ship\n::next Run it\n::next shortcut:gone");
    assert_eq!(
        chips(steps, &ship()),
        [
            Chip {
                label: "Ship it".into(),
                text: "Commit, push, and open a PR".into(),
                shortcut: Some("ship".into()),
            },
            Chip {
                label: "Run it".into(),
                text: "Run it".into(),
                shortcut: None,
            },
        ]
    );
}

mod window {
    use super::super::{
        overlay::{attach_with, open, poll},
        *,
    };
    use gpui::{Modifiers, TestAppContext};
    use sheprd_chat_protocol::Command;
    use sheprd_client::ConnectTarget;

    fn offered() -> ServerMessage {
        let mut transcript = Transcript::new("Claude");
        transcript.status = Status::Idle;
        transcript.entries = vec![agent(1, "Done.\n::next Commit\n::next Run it")];
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        }
    }

    #[gpui::test]
    fn a_chip_sends_its_suggestion_once_and_goes_away(cx: &mut TestAppContext) {
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        let program = Program::new();
        let mut stream = attach_with(&view, &program, offered(), cx);
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-next-1").is_some());
        let chip = cx.debug_bounds("chat-next-1").unwrap();
        cx.simulate_click(chip.center(), Modifiers::default());
        match read(&mut stream) {
            Some(ClientMessage::Command {
                command: Command::Prompt { text, origin, .. },
                ..
            }) => {
                assert_eq!(text, "Run it");
                assert_eq!(origin, Some(TYPED_HERE));
            }
            other => panic!("a prompt, got {other:?}"),
        }
        // Gone before the prompt reaches the transcript: no second send.
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-next-steps").is_none());
    }

    #[gpui::test]
    fn no_chips_while_files_are_copying(cx: &mut TestAppContext) {
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        let program = Program::new();
        let _stream = attach_with(&view, &program, offered(), cx);
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-next-steps").is_some());
        view.update(cx, |view, cx| {
            view.chats.panes_mut().next().unwrap().uploading = 1;
            cx.notify();
        });
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-next-steps").is_none());
    }

    #[gpui::test]
    fn a_shortcut_chip_sends_its_text_and_counts_a_use(cx: &mut TestAppContext) {
        // Another shortcut used once leads until this click's use counts.
        let mut list = super::ship();
        list.shortcuts.insert(
            0,
            super::TextShortcut {
                id: "carry-on".into(),
                title: "Carry on".into(),
                text: "Please continue".into(),
                uses: 1,
                pinned: false,
            },
        );
        cx.update(|cx| crate::text_shortcuts::Store::hold(cx, list));
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        let program = Program::new();
        let mut transcript = Transcript::new("Claude");
        transcript.status = Status::Idle;
        transcript.entries = vec![agent(1, "Done.\n::next shortcut:ship")];
        let mut stream = attach_with(
            &view,
            &program,
            ServerMessage::Snapshot {
                cursor: cursor(1, 0),
                transcript: Box::new(transcript),
            },
            cx,
        );
        poll(&view, &program, cx);
        let chip = cx.debug_bounds("chat-next-0").expect("the shortcut's chip");
        cx.simulate_click(chip.center(), Modifiers::default());
        match read(&mut stream) {
            Some(ClientMessage::Command {
                command: Command::Prompt { text, origin, .. },
                ..
            }) => {
                assert_eq!(text, "Commit, push, and open a PR");
                let hints = origin.expect("an origin").shortcuts;
                let ids: Vec<&str> = hints.iter().map(|hint| hint.id.as_str()).collect();
                // The agent hears the order this use makes.
                assert_eq!(ids, ["ship", "carry-on"]);
                assert_eq!(hints[0].title, "Ship it");
            }
            other => panic!("a prompt, got {other:?}"),
        }
        let uses = cx.update(|_, cx| {
            let list = crate::text_shortcuts::Store::current(cx);
            list.shortcuts
                .iter()
                .find(|shortcut| shortcut.id == "ship")
                .map(|shortcut| shortcut.uses)
        });
        assert_eq!(uses, Some(1));
    }
}
