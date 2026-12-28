//! Turns an update from Sheprd woke: quiet while checks only pass, and led
//! by the news otherwise.

use super::*;
use sheprd_chat_protocol::{
    Automatic, Change, Entry, EntryId, EntryKind, Transcript, TurnEnd, TurnSummary,
};

const CHAT: Chat<'static> = Chat {
    agent: "Claude",
    pane: "w1-p3",
    title: "Automatic update from Sheprd about\u{2026}",
    workspace: "finish webhooks",
};

fn user(text: &str) -> EntryKind {
    EntryKind::User {
        text: text.into(),
        files: 0,
        note: None,
        guest: None,
    }
}

fn update(item: &str) -> EntryKind {
    user(&format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- {item}.",
        Automatic::PullRequests.header()
    ))
}

fn alert(prompts: Vec<EntryKind>, said: &str, end: TurnEnd) -> Option<Notification> {
    alert_as(prompts, said, end, Privacy::Excerpt)
}

fn alert_as(
    prompts: Vec<EntryKind>,
    said: &str,
    end: TurnEnd,
    privacy: Privacy,
) -> Option<Notification> {
    let mut before = Transcript::new("Claude");
    let said = EntryKind::Agent { text: said.into() };
    before.entries = (1..)
        .zip(prompts.into_iter().chain([said]))
        .map(|(id, kind)| Entry {
            id: EntryId(id),
            kind,
        })
        .collect();
    let ended = Change::Push {
        entry: Entry {
            id: EntryId(99),
            kind: EntryKind::Turn(TurnSummary {
                patch: None,
                ended_ms: None,
                duration_ms: 1_000,
                end,
                tokens: None,
            }),
        },
    };
    decide(&CHAT, &before, &ended, privacy)
}

#[test]
fn checks_that_only_passed_send_no_push() {
    let passed = || vec![update("A check passed")];
    assert_eq!(alert(passed(), "Still running.", TurnEnd::Done), None);
    assert_eq!(
        alert_as(passed(), "Still running.", TurnEnd::Done, Privacy::Generic),
        None
    );
    // The agent asks for the person, or could not go on.
    assert!(alert(passed(), "Merge now?\n::wizz", TurnEnd::Done).is_some());
    assert!(alert(passed(), "", TurnEnd::Failed).is_some());
    // The person's own turn, which an update joined.
    let joined = vec![user("Fix the login"), update("A check passed")];
    assert!(alert(joined, "Fixed.", TurnEnd::Done).is_some());
}

#[test]
fn an_update_worth_a_look_leads_its_push() {
    for (item, body) in [
        (
            "A check failed",
            "\u{274c} #7 \u{b7} A check failed\nFixed and pushed.",
        ),
        (
            "All 27 checks on 8bd5dff passed",
            "\u{2705} #7 \u{b7} All 27 checks passed\nFixed and pushed.",
        ),
        (
            "New comment from a reviewer",
            "#7 \u{b7} New comment from a reviewer\nFixed and pushed.",
        ),
    ] {
        let sent = alert(vec![update(item)], "Fixed and pushed.", TurnEnd::Done).unwrap();
        assert_eq!(sent.title, "finish webhooks");
        assert_eq!(sent.body, body);
    }
    // Generic privacy still tells nothing of it.
    let failed = vec![update("A check failed")];
    let sent = alert_as(failed, "Fixed.", TurnEnd::Done, Privacy::Generic).unwrap();
    assert_eq!(sent.body, "Done");
}

#[test]
fn a_title_an_update_gave_is_no_task() {
    let sent = alert(vec![user("Fix the login")], "", TurnEnd::Done).unwrap();
    assert!(!sent.body.contains("Automatic update"), "{}", sent.body);
}
