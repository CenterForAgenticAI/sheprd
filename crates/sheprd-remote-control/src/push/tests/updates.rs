//! Turns nobody asked for, woken by an update from Sheprd or an automation's
//! prompt: quiet unless the agent wants the person or could not go on.

use super::*;
use crate::push::more_reports_come;
use sheprd_chat_protocol::{
    Automatic, Change, Entry, EntryId, EntryKind, Transcript, Turn, TurnEnd, TurnSummary,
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
    alert_in(false, prompts, 0, said, end, privacy)
}

fn alert_in(
    automated: bool,
    prompts: Vec<EntryKind>,
    dropped: u64,
    said: &str,
    end: TurnEnd,
    privacy: Privacy,
) -> Option<Notification> {
    let mut before = Transcript::new("Claude");
    let said = EntryKind::Agent { text: said.into() };
    for (id, kind) in (1..).zip(prompts.into_iter().chain([said])) {
        let entry = Entry {
            id: EntryId(id),
            kind,
        };
        before.apply(&Change::Push { entry }).unwrap();
        // As a chat program sends them: the prompt, then its turn.
        if id == 1 {
            let turn = Some(Turn {
                started_ms: 1,
                automated,
                answered: false,
            });
            before.apply(&Change::Turn { turn }).unwrap();
        }
    }
    if dropped > 0 {
        let before_id = EntryId(dropped + 1);
        before
            .apply(&Change::Truncate { before: before_id })
            .unwrap();
    }
    let ended = Change::Push {
        entry: Entry {
            id: EntryId(99),
            kind: EntryKind::Turn(TurnSummary {
                model: None,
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
fn a_turn_an_update_woke_sends_no_push() {
    for item in [
        "A check passed",
        "A check failed",
        "All 27 checks on 8bd5dff passed",
        "New comment from a reviewer",
    ] {
        for privacy in [Privacy::Excerpt, Privacy::Generic] {
            let sent = alert_as(vec![update(item)], "Fixed.", TurnEnd::Done, privacy);
            assert_eq!(sent, None, "{item}");
        }
    }
    // The person's own turn, which an update joined.
    let joined = vec![user("Fix the login"), update("A check failed")];
    assert!(alert(joined, "Fixed.", TurnEnd::Done).is_some());
    // An update's turn the person joined.
    let joined = vec![update("A check failed"), user("Fix the login")];
    assert!(alert(joined, "Fixed.", TurnEnd::Done).is_some());
}

#[test]
fn an_update_leads_the_push_of_an_agent_that_wants_the_person_or_failed() {
    let woken = || vec![update("A check failed")];
    let sent = alert(woken(), "Merge now?\n::wizz", TurnEnd::Done).unwrap();
    assert!(sent.wizz);
    assert_eq!(sent.title, "finish webhooks");
    assert_eq!(sent.body, "\u{274c} #7 \u{b7} A check failed\nMerge now?");
    assert!(alert(woken(), "", TurnEnd::Failed).is_some());
}

#[test]
fn a_turn_an_automation_started_sends_no_push() {
    let automated = |prompts, said, end| alert_in(true, prompts, 0, said, end, Privacy::Excerpt);
    let prompt = || user("Triage the new issue");
    assert_eq!(automated(vec![prompt()], "Triaged.", TurnEnd::Done), None);
    let joined = vec![prompt(), update("A check passed")];
    assert_eq!(automated(joined, "Triaged.", TurnEnd::Done), None);
    // The same words from the person, and a turn the person wrote in.
    assert!(alert(vec![prompt()], "Triaged.", TurnEnd::Done).is_some());
    let joined = vec![prompt(), user("Label it too")];
    assert!(automated(joined, "Labelled.", TurnEnd::Done).is_some());
    // The agent wants the person, or could not go on.
    assert!(automated(vec![prompt()], "Look\n::wizz", TurnEnd::Done).is_some());
    assert!(automated(vec![prompt()], "", TurnEnd::Failed).is_some());
}

#[test]
fn a_title_an_update_gave_is_no_task() {
    let sent = alert(vec![user("Fix the login")], "", TurnEnd::Done).unwrap();
    assert!(!sent.body.contains("Automatic update"), "{}", sent.body);
}

/// A long turn drops its first entries, never whether the person is in it.
#[test]
fn a_turn_whose_opening_prompt_was_dropped_is_told_from_the_persons() {
    let ended = |automated, prompts| {
        alert_in(
            automated,
            prompts,
            1,
            "Done.",
            TurnEnd::Done,
            Privacy::Excerpt,
        )
    };
    let update = || update("A check failed");
    // The person joined an automation's turn.
    assert!(ended(true, vec![user("Triage"), user("Label it too")]).is_some());
    // An update joined the person's.
    assert!(ended(false, vec![user("Fix the login"), update()]).is_some());
    // Nobody joined an automation's.
    assert_eq!(ended(true, vec![user("Triage"), update()]), None);
}

fn report() -> EntryKind {
    user(&format!(
        "{}\n\nWorker \"Fix the relay\" (pane p_7) finished. Its last reply:\n\n> Fixed.",
        Automatic::Workers.header()
    ))
}

/// A report that came while news of a pull request waited: one prompt, under
/// the first one's header.
fn gathered() -> EntryKind {
    let (EntryKind::User { text: news, .. }, EntryKind::User { text: report, .. }) =
        (update("A check passed"), report())
    else {
        panic!("updates are prompts");
    };
    let (_, report) = report.split_once("\n\n").unwrap();
    user(&format!("{news}\n\n{report}"))
}

#[test]
fn a_turn_a_workers_report_woke_alerts_once_no_more_come() {
    assert!(alert(vec![report()], "All done.", TurnEnd::Done).is_some());
    // Beside news of a pull request too, but not in an automation's chat.
    let both = vec![update("A check passed"), report()];
    assert!(alert(both, "All done.", TurnEnd::Done).is_some());
    assert!(alert(vec![gathered()], "All done.", TurnEnd::Done).is_some());
    let automated = alert_in(
        true,
        vec![report()],
        0,
        "All done.",
        TurnEnd::Done,
        Privacy::Excerpt,
    );
    assert_eq!(automated, None);

    let ended = |end| Change::Push {
        entry: Entry {
            id: EntryId(99),
            kind: EntryKind::Turn(TurnSummary {
                model: None,
                patch: None,
                ended_ms: None,
                duration_ms: 1_000,
                end,
                tokens: None,
            }),
        },
    };
    let in_turn = |kind| {
        let mut before = Transcript::new("Claude");
        before.entries = vec![Entry {
            id: EntryId(1),
            kind,
        }];
        before.turn = Some(Turn {
            started_ms: 1,
            automated: false,
            answered: false,
        });
        before
    };
    let mut before = in_turn(report());
    let done = ended(TurnEnd::Done);
    assert!(more_reports_come(&before, &done, || true));
    assert!(!more_reports_come(&before, &done, || false));
    assert!(!more_reports_come(&before, &ended(TurnEnd::Failed), || {
        true
    }));
    assert!(more_reports_come(&in_turn(gathered()), &done, || true));
    // The person's own turn ends whoever still works.
    assert!(!more_reports_come(&in_turn(user("Hi")), &done, || true));
    before.turn.as_mut().unwrap().answered = true;
    assert!(!more_reports_come(&before, &done, || true));
}

#[test]
fn a_turn_the_person_answered_in_sends_its_push() {
    for (automated, prompt) in [
        (true, user("Triage the new issue")),
        (false, update("A check failed")),
    ] {
        let mut before = Transcript::new("Claude");
        before.entries = vec![Entry {
            id: EntryId(1),
            kind: prompt,
        }];
        for answered in [false, true] {
            before.turn = Some(Turn {
                started_ms: 1,
                automated,
                answered,
            });
            assert_eq!(
                sheprd_chat_protocol::Digest::nobody_asked(&before),
                !answered
            );
        }
    }
}
