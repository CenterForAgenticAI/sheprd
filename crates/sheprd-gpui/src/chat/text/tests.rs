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
fn prompt_time_reads_completed_and_running_turns_without_crossing_prompts() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use chrono::TimeZone;
    use sheprd_chat_protocol::{Entry, EntryId, Image, ImageType, Turn};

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
            patch: None,
            duration_ms,
            ended_ms,
            end: TurnEnd::Done,
            tokens: None,
        }),
    };

    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![
        // Replayed earlier turn without a TurnSummary must not borrow a later turn's time.
        user(1, "Earlier"),
        agent(2, "Reply"),
        // Completed turn with an attached user picture.
        user(3, "Look"),
        image(4, Author::User),
        agent(5, "Seen"),
        ended(6, 98_000, Some(ended_ms)),
        // Image-only user turn with corrupt duration > ended_ms.
        image(7, Author::User),
        agent(8, "Hmm"),
        ended(9, 10_000, Some(5_000)),
        // Running turn started at `ended_ms + 120_000`.
        user(10, "Fix all findings"),
    ];
    transcript.turn = Some(Turn {
        started_ms: ended_ms + 120_000,
        automated: false,
        answered: false,
    });

    let seen = crate::chat::times::Seen::default();
    assert_eq!(prompt_time_ms(&transcript, 0, &seen), None);
    assert_eq!(prompt_time_ms(&transcript, 1, &seen), None);
    assert_eq!(
        prompt_time_ms(&transcript, 2, &seen),
        Some(ended_ms - 98_000)
    );
    assert_eq!(prompt_time(&transcript, 2, &seen).as_deref(), Some("14:05"));
    assert_eq!(prompt_time_ms(&transcript, 4, &seen), None);
    assert_eq!(prompt_time_ms(&transcript, 5, &seen), None);
    assert_eq!(prompt_time_ms(&transcript, 6, &seen), None);
    assert_eq!(
        prompt_time_ms(&transcript, 9, &seen),
        Some(ended_ms + 120_000)
    );
    assert_eq!(prompt_time(&transcript, 9, &seen).as_deref(), Some("14:09"));
    Ok(())
}
