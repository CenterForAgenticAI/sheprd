mod window;

use crate::chat::next_steps::{Chip, asks, chips, offer, steps};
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
    assert!(!offered.continues);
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
                run: None,
            },
            Chip {
                label: "Run it".into(),
                text: "Run it".into(),
                shortcut: None,
                run: None,
            },
        ]
    );
}

fn handed_over(id: u64, kept: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Handoff(sheprd_chat_protocol::HandedOver {
            once: None,
            from: Some(sheprd_chat_protocol::Agent::Codex),
            kept,
            omitted: 0,
            resumed: false,
            to: sheprd_chat_protocol::Agent::Claude,
        }),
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

fn turn(id: u64, end: sheprd_chat_protocol::TurnEnd) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Turn(sheprd_chat_protocol::TurnSummary {
            model: None,
            patch: None,
            duration_ms: 2_000,
            ended_ms: None,
            end,
            tokens: None,
        }),
    }
}

#[test]
fn a_stopped_turn_offers_to_continue_in_case_it_was_a_stray_click() {
    use sheprd_chat_protocol::TurnEnd;
    let reply = agent(1, "Reading the code.\n::next Commit");
    let stopped = vec![reply.clone(), turn(2, TurnEnd::Cancelled)];
    let offered = offer(&idle(stopped.clone()), None).expect("offered");
    assert_eq!(offered.entry, EntryId(2));
    assert_eq!(offered.steps, ["Continue where you left off"]);
    assert!(offered.continues);
    assert_eq!(offer(&idle(stopped), Some(EntryId(2))), None);
    // A turn that ended by itself offers its reply's suggestions instead.
    let done = offer(&idle(vec![reply, turn(2, TurnEnd::Done)]), None).expect("offered");
    assert_eq!(
        (done.entry, done.steps),
        (EntryId(1), vec!["Commit".to_owned()])
    );
}

#[test]
fn only_held_followups_can_coexist_with_the_stopped_turn() {
    let mut chat = idle(vec![turn(2, sheprd_chat_protocol::TurnEnd::Cancelled)]);
    chat.queued.push(sheprd_chat_protocol::Queued {
        attachments: vec![],
        edit_token: None,
        guest: None,
        held: true,
        id: sheprd_chat_protocol::CommandId::random(),
        once: None,
        steered: false,
        text: "Later".into(),
    });
    assert!(offer(&chat, None).is_some_and(|offer| offer.continues));
    chat.queued[0].held = false;
    assert_eq!(offer(&chat, None), None);
    chat.queued[0].held = true;
    chat.entries.push(agent(3, "::next Review"));
    assert_eq!(offer(&chat, None), None);
}

#[test]
fn a_suggestion_with_a_command_runs_it_where_the_chat_can() {
    use crate::chat::next_steps::current;
    use crate::pull_request::{MergeMethod, ReviewDecision, green_fixture};
    use sheprd_remote_control::control::recommendations::{Checkout, PrFacts, RailFacts};

    let mut pr = green_fixture().unwrap();
    pr.url = "https://github.com/acme/api/pull/8".into();
    pr.review_decision = ReviewDecision::Approved;
    pr.head_ref_oid = "a".repeat(40);
    pr.merge_methods = vec![MergeMethod::Squash];
    let checkout = Checkout {
        pr: PrFacts::of(&pr),
        ..Default::default()
    };
    let live = checkout.suggest(&RailFacts::default());
    let mut transcript = idle(vec![agent(
        1,
        "Ready.\n::next Merge #8\n::next Run the tests `$ just test`",
    )]);
    let shown = |transcript: &Transcript| {
        let (_, chips) =
            current(transcript, None, &[], &live, &TextShortcuts::default()).expect("offered");
        chips
            .into_iter()
            .map(|chip| (chip.label, chip.run))
            .collect::<Vec<_>>()
    };
    let text = |transcript: &Transcript| {
        let (_, chips) =
            current(transcript, None, &[], &live, &TextShortcuts::default()).expect("offered");
        chips[0].text.clone()
    };
    assert_eq!(text(&transcript), "Merge PR #8");
    // The agent's own words for the same merge are left out.
    assert_eq!(
        shown(&transcript),
        [
            ("Merge PR #8".to_owned(), None),
            ("Run the tests".to_owned(), None)
        ]
    );
    transcript.runs_commands = true;
    transcript.private_commands = true;
    let merge = format!(
        "gh pr merge 8 --repo acme/api --squash --match-head-commit {}",
        pr.head_ref_oid
    );
    assert_eq!(
        shown(&transcript),
        [
            ("Merge PR #8".to_owned(), Some(merge.clone())),
            ("Run the tests".to_owned(), Some("just test".to_owned()))
        ]
    );
    // Editing it keeps the command.
    assert_eq!(text(&transcript), format!("Merge PR #8 `$ {merge}`"));
}

#[test]
fn live_recommendations_follow_the_checkout_without_a_new_reply() {
    use crate::chat::next_steps::{current, with_history};
    use crate::pull_request::{MergeState, ReviewDecision, State, ci_fixture, green_fixture};
    use sheprd_remote_control::control::recommendations::{Checkout, PrFacts, RailFacts};

    let transcript = idle(vec![agent(1, "Done.")]);
    let shortcuts = TextShortcuts::new(
        [TextShortcut {
            id: "ci".into(),
            title: "Fix CI".into(),
            text: "Inspect the job, fix it".into(),
            uses: 0,
            pinned: false,
        }],
        1,
    );
    let mut pr = ci_fixture().unwrap();
    let mut checkout = Checkout {
        pr: PrFacts::of(&pr),
        ..Default::default()
    };
    let mut rail = RailFacts::default();
    let failed = checkout.suggest(&rail);
    let (_, chips) = current(&transcript, None, &[], &failed, &shortcuts).unwrap();
    assert_eq!(chips.len(), 1);
    assert_eq!(chips[0].text, "Inspect the job, fix it");
    assert_eq!(
        with_history(&transcript, &shortcuts, &failed)[0].chip,
        chips[0]
    );
    let hidden = [failed.hints[0].key.clone()];
    assert!(current(&transcript, Some(EntryId(1)), &hidden, &failed, &shortcuts).is_none());
    pr.head_ref_oid = "a".repeat(40);
    pr.merge_state_status = MergeState::Dirty;
    checkout.pr = PrFacts::of(&pr);
    rail.tests = Some(42);
    let next = checkout.suggest(&rail);
    let (_, chips) = current(&transcript, Some(EntryId(1)), &hidden, &next, &shortcuts).unwrap();
    assert_eq!(
        chips.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        ["Resolve conflicts", "Fix CI", "Fix failing tests"]
    );

    let mut pr = green_fixture().unwrap();
    pr.review_decision = ReviewDecision::Approved;
    checkout.pr = PrFacts::of(&pr);
    let rev = checkout.pr.as_ref().unwrap().revision;
    rail.tests = None;
    rail.issues = Some((rev, 2, 9));
    assert_eq!(
        checkout.suggest(&rail).hints[0].label,
        "Address 2 review issues"
    );
    rail.issues = Some((rev.wrapping_add(1), 2, 9));
    let green = checkout.suggest(&rail);
    let reply = idle(vec![agent(
        1,
        "::next shortcut:ci\n::next A\n::next B\n::next C",
    )]);
    let (_, chips) = current(&reply, None, &[], &green, &shortcuts).unwrap();
    assert_eq!(
        chips.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        ["Merge PR #8", "A", "B"]
    );
    pr.state = State::Closed;
    checkout.pr = PrFacts::of(&pr);
    assert!(checkout.suggest(&rail).hints.is_empty());
}

#[test]
fn a_reply_ending_with_a_question_offers_only_its_own_answers() {
    assert!(asks(
        "Step 1 plus step 2 is a first PR.\n\nWant me to start on step 1 + 2?"
    ));
    assert!(asks("**Ship it?**\n\n::wizz"));
    assert!(!asks("Is that right? It is.\n"));
    assert!(!asks("Does this compile?\n```rust\nfn main() {}\n```"));
    assert!(!asks("```\nwhy?\n```"));
    assert!(asks(":::loud Ship it? :::"));
    assert!(!asks("Example:\n\n    Continue?"));
    assert!(!asks(":::slam ```text\nwhy?\n```\n:::"));

    // No answer is made up for a question that comes with none.
    let question = agent(4, "Plan ready.\nWant me to start?");
    assert_eq!(offer(&idle(vec![question]), None), None);
    let own = "Which one?\n::next The first\n::next The second";
    let own = offer(&idle(vec![agent(5, own)]), None).expect("own");
    assert_eq!(own.steps, ["The first", "The second"]);
    assert!(own.answers);
    let done = offer(&idle(vec![agent(6, "Done.\n::next Commit")]), None).expect("done");
    assert!(!done.answers);
}

#[test]
fn answers_come_before_the_live_recommendations() {
    use crate::chat::next_steps::current;
    use sheprd_remote_control::control::recommendations::{Hint, Recommendations};

    let hint = |key: &str| Hint {
        key: key.into(),
        label: key.into(),
        shortcut: None,
        run: None,
        step: Default::default(),
    };
    let live = Recommendations {
        hints: vec![hint("Commit"), hint("B"), hint("C")],
        ..Default::default()
    };
    let labels = |text: &str| {
        let transcript = idle(vec![agent(1, text)]);
        let (_, chips) =
            current(&transcript, None, &[], &live, &TextShortcuts::default()).expect("offered");
        chips.into_iter().map(|c| c.label).collect::<Vec<_>>()
    };
    // Three at most, as on the phones.
    assert_eq!(
        labels("Push it too?\n::next Yes, push it\n::next No, wait"),
        ["Yes, push it", "No, wait", "Commit"]
    );
    // An answer keeps its place over the same live suggestion.
    assert_eq!(
        labels("What now?\n::next Test it\n::next commit"),
        ["Test it", "commit", "B"]
    );
    // Without answers, and without a question, the live ones lead.
    assert_eq!(labels("Push it too?"), ["Commit", "B", "C"]);
    assert_eq!(labels("Done.\n::next Test it"), ["Commit", "B", "C"]);

    // A live shortcut that sends an answer's words leaves its place to another.
    let mut shortcuts = ship();
    shortcuts.shortcuts[0].title = "Commit".into();
    let words = shortcuts.shortcuts[0].text.clone();
    let mut live = live;
    live.hints[0].shortcut = Some("Commit".into());
    let reply = format!("Ship it?\n::next {words}\n::next No, wait");
    let transcript = idle(vec![agent(1, &reply)]);
    let (_, chips) = current(&transcript, None, &[], &live, &shortcuts).expect("offered");
    assert_eq!(
        chips.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        [words.as_str(), "No, wait", "B"]
    );
}
