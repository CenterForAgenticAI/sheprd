use crate::chat::next_steps::{offer, steps};
use sheprd_chat_protocol::{Entry, EntryId, EntryKind, Status, Transcript};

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
