use super::*;
use sheprd_chat_protocol::Tokens;

fn plain(text: String) -> String {
    text.replace(['\u{2068}', '\u{2069}'], "")
}

/// English reads as the protocol's own `display` writes it.
#[test]
fn english_matches_the_protocol() {
    for ms in [950, 12_000, 184_000, 3_720_000] {
        assert_eq!(plain(duration(ms)), display::duration(ms));
    }
    let ends = [
        TurnEnd::Done,
        TurnEnd::Cancelled,
        TurnEnd::Limit,
        TurnEnd::Refused,
        TurnEnd::Failed,
        TurnEnd::Other,
    ];
    let tokens = [
        None,
        Some(Tokens {
            input: 3_200,
            output: 450,
            ..Tokens::default()
        }),
        Some(Tokens {
            input: 18_600,
            output: 1_200_000,
            thought: 90,
            ..Tokens::default()
        }),
    ];
    for end in ends {
        for tokens in &tokens {
            let summary = TurnSummary {
                model: None,
                patch: None,
                duration_ms: 12_000,
                ended_ms: None,
                end,
                tokens: *tokens,
            };
            assert_eq!(plain(turn(&summary)), summary.describe());
        }
    }
}

#[test]
fn divider_shows_the_recorded_local_finish_time_before_usage() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use chrono::TimeZone;

    let at = Local
        .with_ymd_and_hms(2025, 2, 12, 14, 7, 36)
        .single()
        .context("expected a unique local time for the recorded turn")?;
    let mut summary = TurnSummary {
        model: None,
        patch: None,
        duration_ms: 98_000,
        ended_ms: Some(at.timestamp_millis() as u64),
        end: TurnEnd::Done,
        tokens: None,
    };
    assert_eq!(plain(turn(&summary)), "Worked 1m 38s · 14:07");
    summary.tokens = Some(Tokens {
        input: 3200,
        output: 450,
        ..Tokens::default()
    });
    assert_eq!(
        plain(turn(&summary)),
        "Worked 1m 38s · 14:07 · 3.2k in · 450 out"
    );
    summary.ended_ms = Some(u64::MAX);
    assert_eq!(plain(turn(&summary)), summary.describe());
    Ok(())
}

#[test]
fn visible_ages_share_a_deadline_and_catch_up_after_sleep() {
    let clock = AgeClock::default();
    let label = |turn, now| clock.label(turn, now).map(plain);
    assert_eq!(label(Some(12_345), 12_000).as_deref(), Some("just now"));
    let ended = Some(1000);
    assert_eq!(label(ended, 60_999).as_deref(), Some("just now"));
    assert!(!clock.refresh_due(60_999));
    assert!(clock.refresh_due(61_000));
    assert!(!clock.refresh_due(61_000));
    assert_eq!(label(ended, 61_000).as_deref(), Some("1 min ago"));
    assert!(clock.refresh_due(3_601_000));
    assert_eq!(label(ended, 3_601_000).as_deref(), Some("1h00 ago"));
    assert!(clock.refresh_due(3_661_000));
    assert_eq!(label(ended, 3_661_000).as_deref(), Some("1h01 ago"));
    assert!(clock.refresh_due(3_721_000));
    for missing in [None, Some(u64::MAX)] {
        assert_eq!(label(missing, 3_721_000), None);
    }
    assert!(!clock.refresh_due(u64::MAX));
}

#[test]
fn prompt_time_reads_completed_and_running_turns_without_borrowing_earlier_starts()
-> anyhow::Result<()> {
    use anyhow::Context as _;
    use chrono::TimeZone;
    use sheprd_chat_protocol::{
        Change, Entry, EntryId, Image, ImageType, NoticeLevel, SessionInfo, Status, Turn,
    };

    let at = Local
        .with_ymd_and_hms(2025, 2, 12, 14, 7, 36)
        .single()
        .context("expected a unique local time")?;
    let ended_ms = at.timestamp_millis() as u64;
    let user = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files: 0,
            note: None,
        },
    };
    let agent = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    };
    let image = |id, author| Entry {
        id: EntryId(id),
        kind: EntryKind::Image {
            author,
            image: Image {
                data: String::new(),
                kind: ImageType::Png,
                id: None,
                byte_len: None,
            },
            caption: None,
        },
    };
    let ended = |id, duration_ms, ended_ms| Entry {
        id: EntryId(id),
        kind: EntryKind::Turn(TurnSummary {
            model: None,
            patch: None,
            duration_ms,
            ended_ms,
            end: TurnEnd::Done,
            tokens: None,
        }),
    };

    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: true,
        continued: Some(EntryId(3)),
        cwd: None,
        id: "s1".into(),
        title: None,
    });
    transcript.entries = vec![
        // Replayed earlier turn before `continued` must not borrow a later turn's time.
        user(1, "Earlier"),
        agent(2, "Reply"),
        Entry {
            id: EntryId(3),
            kind: EntryKind::Notice {
                answers: Vec::new(),
                details: None,
                level: NoticeLevel::Info,
                text: "Continued".into(),
            },
        },
        // Completed turn with an attached user picture and a steered follow-up.
        user(4, "Look"),
        image(5, Author::User),
        agent(6, "Seen"),
        user(7, "Also check tests"),
        agent(8, "Checked"),
        ended(9, 98_000, Some(ended_ms)),
        // Image-only user turn with corrupt duration > ended_ms.
        image(10, Author::User),
        agent(11, "Hmm"),
        ended(12, 10_000, Some(5_000)),
        // Running turn with a steered second prompt.
        user(13, "Fix all findings"),
        agent(14, "Working"),
        user(15, "And add a test"),
    ];
    transcript.turn = Some(Turn {
        started_ms: ended_ms + 120_000,
        automated: false,
        answered: false,
    });

    let empty = crate::chat::times::Seen::default();
    assert_eq!(prompt_time_ms(&transcript, 0, &empty), None);
    assert_eq!(prompt_time_ms(&transcript, 1, &empty), None);
    // Turn starter gets ended_ms - duration_ms; steered follow-up does not borrow it.
    assert_eq!(
        prompt_time_ms(&transcript, 3, &empty),
        Some(ended_ms - 98_000)
    );
    assert_eq!(
        prompt_time(&transcript, 3, &empty).as_deref(),
        Some("14:05")
    );
    assert_eq!(prompt_time_ms(&transcript, 4, &empty), None);
    assert_eq!(prompt_time_ms(&transcript, 6, &empty), None);
    assert_eq!(prompt_time_ms(&transcript, 9, &empty), None);
    // Running turn starter gets started_ms; steered follow-up omits time unless seen live.
    assert_eq!(
        prompt_time_ms(&transcript, 12, &empty),
        Some(ended_ms + 120_000)
    );
    assert_eq!(
        prompt_time(&transcript, 12, &empty).as_deref(),
        Some("14:09")
    );
    assert_eq!(prompt_time_ms(&transcript, 14, &empty), None);

    // When the window saw the steered prompt arrive live, it uses its own arrival time.
    let mut live_seen = crate::chat::times::Seen::default();
    let steered_at = ended_ms + 300_000;
    live_seen.record(
        &Change::Push {
            entry: user(15, "And add a test"),
        },
        &transcript,
        true,
        steered_at,
    );
    assert_eq!(
        prompt_time_ms(&transcript, 14, &live_seen),
        Some(steered_at)
    );
    assert_eq!(
        prompt_time(&transcript, 14, &live_seen).as_deref(),
        Some("14:12")
    );
    Ok(())
}

#[test]
fn a_turn_names_the_model_that_answered() {
    let summary = TurnSummary {
        model: Some("Sonnet 5.6".to_owned()),
        patch: None,
        duration_ms: 14_000,
        ended_ms: None,
        end: TurnEnd::Done,
        tokens: None,
    };
    assert_eq!(plain(turn(&summary)), "Sonnet 5.6 \u{b7} Worked 14s");
    assert_eq!(plain(turn(&summary)), summary.describe());
}

#[test]
fn the_lines_around_a_prompt_answered_once_match_the_protocol() {
    use sheprd_chat_protocol::{Agent, HandedOver};
    let marks = OnceContext::ALL
        .into_iter()
        .flat_map(|context| {
            [Some("Sonnet 5.6".to_owned()), None].map(|model| OnceMark::Began { model, context })
        })
        .chain([Some("Opus 5.6".to_owned()), None].map(|model| OnceMark::Ended { model }));
    for once in marks {
        let words = once.text(Agent::Claude);
        let divider = HandedOver {
            from: Some(Agent::Claude),
            kept: 3,
            omitted: 0,
            resumed: false,
            to: Agent::Claude,
            once: Some(once),
        };
        assert_eq!(plain(handoff(&divider)), words);
    }
}
