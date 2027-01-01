use sheprd_chat_protocol::{Entry, EntryId, EntryKind, Transcript, TurnEnd, TurnSummary};

fn turn(id: u64, ended_ms: Option<u64>) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Turn(TurnSummary {
            model: None,
            patch: None,
            duration_ms: 1000,
            ended_ms,
            end: TurnEnd::Done,
            tokens: None,
        }),
    }
}

#[test]
fn a_row_dates_the_chat_by_its_latest_turn() {
    let mut transcript = Transcript::new("Claude");
    assert_eq!(transcript.last_turn_ended_ms(), None);
    transcript.entries = vec![
        turn(1, Some(1_000)),
        Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "Done.".into(),
            },
        },
        turn(3, Some(2_000)),
    ];
    assert_eq!(transcript.last_turn_ended_ms(), Some(2_000));
    // A turn from an older program has no time; an earlier turn's would
    // date the chat wrongly.
    transcript.entries.push(turn(4, None));
    assert_eq!(transcript.last_turn_ended_ms(), None);
}

#[test]
fn an_update_is_never_a_rows_prompt() {
    use crate::hub::chat::{first_prompt, last_prompt};
    let user = |id, text: String| Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text,
            files: 0,
            note: None,
            guest: None,
        },
    };
    let update = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check failed.",
        sheprd_chat_protocol::Automatic::PullRequests.header()
    );
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![
        user(1, update.clone()),
        user(2, "Fix the login".into()),
        user(3, "Now the logout".into()),
        user(4, update),
    ];
    assert_eq!(first_prompt(&transcript).as_deref(), Some("Fix the login"));
    assert_eq!(last_prompt(&transcript).as_deref(), Some("Now the logout"));
}
