#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{Need, amount, choice_factor, line, need, selection, suggestion};
use sheprd_chat_protocol::{
    Choice, ConfigOption, OptionCategory, OptionKind, SessionInfo, Status, Transcript,
};
use sheprd_traces::{
    credit::{
        PlanRead,
        estimate::{Estimate, Reply, estimate},
    },
    usage::{Speed, Tokens},
};

const HOUR: i64 = 60 * 60 * 1000;
const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5";

fn choice(id: &str, name: &str) -> Choice {
    Choice {
        description: None,
        group: None,
        id: id.into(),
        name: name.into(),
    }
}

fn select(
    id: &str,
    category: OptionCategory,
    choices: &[(&str, &str)],
    current: &str,
) -> ConfigOption {
    ConfigOption {
        category,
        description: None,
        id: id.into(),
        kind: OptionKind::Select {
            choices: choices.iter().map(|(id, name)| choice(id, name)).collect(),
            current: current.into(),
        },
        name: id.into(),
    }
}

fn chat(model: &str, effort: &str) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.session = Some(SessionInfo {
        can_steer: false,
        continued: None,
        cwd: None,
        id: "s1".into(),
        title: None,
    });
    transcript.options = vec![
        select(
            "model",
            OptionCategory::Model,
            &[("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")],
            model,
        ),
        select(
            "effort",
            OptionCategory::ThoughtLevel,
            &[("low", "Low"), ("high", "High"), ("max", "Max")],
            effort,
        ),
    ];
    transcript
}

/// An hour of Opus work in session `s1`, and plan reads around it where
/// one API dollar used 2% of the window.
fn learned(now: i64) -> Estimate {
    let replies: Vec<Reply> = (0..20)
        .map(|n| Reply {
            at: now - HOUR + n * 3 * 60_000,
            session: "s1".into(),
            model: OPUS.into(),
            speed: Speed::Standard,
            tokens: Tokens {
                input: 1_000,
                output: 2_000,
                ..Tokens::default()
            },
        })
        .collect();
    let reads: Vec<PlanRead> = (0..=6)
        .map(|n| {
            let at = now - HOUR - 60_000 + n * 10 * 60_000;
            let dollars: f64 = replies
                .iter()
                .filter(|reply| reply.at <= at)
                .map(|_| 0.044)
                .sum();
            PlanRead {
                at,
                host: "local".into(),
                provider: "claude".into(),
                account: None,
                window: "session".into(),
                used: 2. * dollars,
                resets_at: Some(now + 3 * HOUR),
                length_s: None,
            }
        })
        .collect();
    estimate(&reads, &[], &replies, now)
}

#[test]
fn the_line_shows_a_prompt_this_chat_and_the_last_hour() {
    let now = 500 * HOUR;
    let estimate = learned(now);
    let transcript = chat("opus", "high");
    let selection = selection(&transcript, &estimate).unwrap();
    assert_eq!(selection.family, OPUS);
    assert_eq!(selection.effort.as_deref(), Some("high"));
    let line = line(&transcript, &estimate).unwrap();
    assert_eq!(line.parts.len(), 3, "{:?}", line.parts);
    assert!(line.parts[0].ends_with("/prompt"), "{:?}", line.parts);
    assert!(
        line.parts[1].contains('%'),
        "measured as a share: {:?}",
        line.parts
    );
    assert!(line.parts[2].contains("last hour"));
    assert!(
        line.hint.iter().any(|hint| hint.contains("$0.88")),
        "{:?}",
        line.hint
    );
}

#[test]
fn menus_show_how_each_other_choice_compares() {
    let estimate = learned(500 * HOUR);
    let transcript = chat("opus", "high");
    let model = transcript.option(OptionCategory::Model).unwrap();
    assert_eq!(
        choice_factor(&transcript, model, &choice("opus", "Opus"), &estimate),
        None,
        "the current choice has no factor"
    );
    let sonnet = choice_factor(&transcript, model, &choice("sonnet", "Sonnet"), &estimate).unwrap();
    // Sonnet's API prices are half of Opus's; it has no measured weight.
    assert!((sonnet.ratio - 0.5).abs() < 0.01, "{sonnet:?}");
    assert!(!sonnet.measured);
    let effort = transcript.option(OptionCategory::ThoughtLevel).unwrap();
    let low = choice_factor(&transcript, effort, &choice("low", "Low"), &estimate).unwrap();
    let max = choice_factor(&transcript, effort, &choice("max", "Max"), &estimate).unwrap();
    assert!(low.ratio < 1. && max.ratio > 1., "{low:?} {max:?}");
    assert_eq!(estimate.family("sonnet", "Sonnet").as_deref(), Some(SONNET));
}

#[test]
fn a_light_draft_suggests_a_lighter_model_and_deep_work_a_stronger_one() {
    let estimate = learned(500 * HOUR);
    let on_opus = chat("opus", "high");
    let (need, choice, factor) =
        suggestion(&on_opus, "fix the typo in the README", &estimate).unwrap();
    assert_eq!(need, Need::Light);
    assert_eq!(choice.id, "sonnet", "the smallest step down saving half");
    assert!(factor.ratio <= 0.6);

    let on_haiku = chat("haiku", "high");
    let (need, choice, _) = suggestion(
        &on_haiku,
        "Investigate why the sync deadlocks under load and design a fix",
        &estimate,
    )
    .unwrap();
    assert_eq!(need, Need::Deep);
    assert_eq!(choice.id, "sonnet", "the smallest step up");

    assert!(
        suggestion(&on_haiku, "fix the typo", &estimate).is_none(),
        "already light"
    );
    let mut running = chat("opus", "high");
    running.status = Status::Working;
    assert!(suggestion(&running, "fix the typo", &estimate).is_none());
}

#[test]
fn drafts_are_read_for_light_and_deep_work() {
    assert_eq!(need("rename foo to bar"), Some(Need::Light));
    assert_eq!(need("commit and push"), Some(Need::Light));
    assert_eq!(need("why does the build fail on CI?"), Some(Need::Deep));
    assert_eq!(need("refactor the session module"), Some(Need::Deep));
    assert_eq!(need(&"word ".repeat(400)), Some(Need::Deep));
    assert_eq!(need(""), None);
    assert_eq!(need("/compact"), None, "slash commands are the agent's");
    let middling = "Add a setting for the sidebar width and use it where the sidebar is drawn, \
                    keeping the current default.";
    assert_eq!(need(middling), None, "neither: no suggestion");
    assert_eq!(need("```\nlet x = 1;\n```"), None);
}

#[test]
fn amounts_read_as_shares_or_prices() {
    assert_eq!(amount(Some(0.04), 1.), "<0.1%");
    assert_eq!(amount(Some(0.84), 1.), "0.8%");
    assert_eq!(amount(Some(14.2), 1.), "14%");
    assert_eq!(amount(None, 0.004), "<$0.01");
    assert_eq!(amount(None, 0.42), "$0.42");
}

#[test]
fn a_narrow_chat_keeps_its_buttons_before_the_credit_line() {
    use super::Room;
    use gpui::px;
    assert_eq!(Room::of(px(1200.)), Room::Full);
    assert_eq!(Room::of(px(700.)), Room::Prompt);
    assert_eq!(Room::of(px(480.)), Room::None);
}
