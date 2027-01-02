use super::*;
use sheprd_chat_protocol::{Entry, EntryId, Turn, TurnEnd, TurnSummary};

fn own() -> PullRequest {
    PullRequest::parse("https://github.com/o/r/pull/7").unwrap()
}

fn running(texts: &[&str]) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.turn = Some(Turn {
        started_ms: 1,
        automated: false,
        answered: false,
    });
    let user = |text: &str| EntryKind::User {
        files: 0,
        guest: None,
        note: None,
        text: text.into(),
    };
    let ended = EntryKind::Turn(TurnSummary {
        model: None,
        duration_ms: 1,
        end: TurnEnd::Done,
        ended_ms: None,
        patch: None,
        tokens: None,
    });
    transcript.entries = [user("Add a button"), ended]
        .into_iter()
        .chain(texts.iter().map(|text| user(text)))
        .zip(1..)
        .map(|(kind, id)| Entry {
            id: EntryId(id),
            kind,
        })
        .collect();
    transcript
}

#[test]
fn the_buttons_prompt_carries_the_shortcuts_rules() {
    let text = prompt(&own());
    assert!(text.contains("https://github.com/o/r/pull/7"));
    assert!(text.contains(rules!()) && GET_PRS_READY.contains(rules!()));
    // It pushes without asking, so strangers' comments must not steer it.
    assert!(text.contains("people with write access"));
    assert!(text.contains("up to date with its base branch"));
    assert!(text.contains("Never merge it yourself."));
    assert!(text.contains("`sheprd chat rail prs-ready done`"));
    assert!(starts(&text) && starts(GET_PRS_READY));
    assert!(!starts(STOPPED) && !starts("Get lunch ready"));
    for prompt in [text.as_str(), GET_PRS_READY] {
        let more = format!("{prompt}\n\nAlso rename the button.");
        assert!(!starts(&more), "what the person added is theirs");
    }
}

#[test]
fn only_a_turn_that_gets_them_ready_is_cancelled() {
    let text = prompt(&own());
    let news = format!(
        "{}\n\no/r#7 (https://github.com/o/r/pull/7):\n- A check failed.",
        Automatic::PullRequests.header()
    );
    assert_eq!(Automatic::of(&news), Some(Automatic::PullRequests));
    assert!(holds_turn(&running(&[&text])));
    assert!(holds_turn(&running(&[&text, &news])));
    assert!(!holds_turn(&running(&[])));
    // The person's own words in the turn keep it running.
    assert!(!holds_turn(&running(&["Also rename it"])));
    assert!(!holds_turn(&running(&["Also rename it", &news])));
    assert!(!holds_turn(&running(&[&format!("{text} Also rename it")])));
    let worker = format!("{news}\n\nWorker \"Rename it\" (w1:p2) finished.");
    assert!(!holds_turn(&running(&[&worker])));
    let mut idle = running(&[&text]);
    idle.turn = None;
    assert!(!holds_turn(&idle));
}

fn queued(text: String) -> sheprd_chat_protocol::Queued {
    sheprd_chat_protocol::Queued {
        once: None,
        edit_token: None,
        attachments: Vec::new(),
        guest: None,
        held: false,
        id: sheprd_chat_protocol::CommandId::random(),
        steered: false,
        text,
    }
}

#[test]
fn stop_preserves_other_work_steered_into_the_turn_before_it_is_confirmed() {
    let text = prompt(&own());
    let mut transcript = running(&[&text]);
    transcript.queued.push(queued("Also rename it".into()));
    assert!(holds_turn(&transcript), "waiting for a separate turn");
    transcript.queued[0].steered = true;
    assert!(!holds_turn(&transcript), "already sent into this turn");
    transcript.queued[0].text = text;
    assert!(holds_turn(&transcript), "only PR work was sent");
}

#[test]
fn it_was_heard_once_a_prompt_of_it_reached_the_agent() {
    let text = prompt(&own());
    assert!(!heard(&running(&["Also rename it"])));
    assert!(heard(&running(&[&text, "Also rename it"])));
    assert!(heard(&running(&[&format!("{text} Also rename it")])));
    let mut transcript = running(&["Also rename it"]);
    transcript.queued.push(queued(text));
    assert!(!heard(&transcript), "still queued");
    transcript.queued[0].steered = true;
    assert!(heard(&transcript));
}
