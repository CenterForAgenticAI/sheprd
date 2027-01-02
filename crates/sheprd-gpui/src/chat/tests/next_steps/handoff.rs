use super::*;

#[test]
fn lumen_recognizes_handoffs_from_before_the_rename() {
    let mut entry = handed_over(1, 2);
    let EntryKind::Handoff(handoff) = &mut entry.kind else {
        panic!("expected a handoff")
    };
    handoff.to = sheprd_chat_protocol::Agent::Moltis;
    let mut chat = idle(vec![entry]);
    for name in ["Moltis", "Lumen"] {
        chat.agent = name.into();
        assert!(crate::chat::models::is_moltis(&chat));
        assert!(offer(&chat, None).is_some_and(|offer| offer.continues));
    }
}

#[test]
fn an_agent_that_took_over_offers_to_continue_until_prompted() {
    let reply = agent(1, "Working on it.\n::next Commit");
    let switched = Entry {
        id: EntryId(3),
        kind: EntryKind::Notice {
            answers: Vec::new(),
            details: None,
            level: sheprd_chat_protocol::NoticeLevel::Info,
            text: "Switched to Claude.".into(),
        },
    };
    let entries = vec![reply.clone(), handed_over(2, 2), switched];
    let offered = offer(&idle(entries.clone()), None).expect("offered");
    assert_eq!(offered.entry, EntryId(2));
    assert_eq!(offered.steps, ["Continue where you left off"]);
    assert!(offered.continues);
    // Dismissed, it offers nothing, not even the earlier reply's.
    assert_eq!(offer(&idle(entries.clone()), Some(EntryId(2))), None);
    // Prompted since, the conversation went with that prompt.
    let mut prompted = entries;
    prompted.push(Entry {
        id: EntryId(4),
        kind: EntryKind::User {
            text: "proceed".into(),
            files: 0,
            note: None,
            guest: None,
        },
    });
    assert_eq!(offer(&idle(prompted), None), None);
    // With nothing handed over, there is nothing to continue.
    assert_eq!(
        offer(&idle(vec![reply.clone(), handed_over(2, 0)]), None),
        None
    );
    // Switched back to Codex before prompting Claude: Claude's handoff is
    // not Codex's to continue.
    let mut back = idle(vec![reply, handed_over(2, 2)]);
    back.agent = "Codex".into();
    assert_eq!(offer(&back, None), None);
}

#[test]
fn a_prompt_answered_once_leaves_the_answers_own_suggestions() {
    use sheprd_chat_protocol::OnceMark;
    let mut back = handed_over(3, 2);
    if let EntryKind::Handoff(handoff) = &mut back.kind {
        handoff.once = Some(OnceMark::Ended { model: None });
    }
    let offered = offer(
        &idle(vec![agent(1, "Done.\n::next Commit"), back.clone()]),
        None,
    )
    .expect("offered");
    assert_eq!((offered.entry, offered.continues), (EntryId(1), false));
    assert_eq!(offered.steps, ["Commit"]);
    // An answer that suggests nothing leaves nothing to continue.
    assert_eq!(offer(&idle(vec![agent(1, "Done."), back]), None), None);
}
