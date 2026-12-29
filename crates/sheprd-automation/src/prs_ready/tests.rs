use super::*;
use serde_json::json;
use sheprd_chat_protocol::{RailAction, RailComponent, RailListItem, RailTone, watch::MAX_WATCHES};

fn pull(number: u64, more: Json) -> Json {
    let mut pull = json!({
        "url": format!("https://github.com/o/r/pull/{number}"),
        "name": format!("o/r#{number}"),
        "number": number,
        "state": "open",
        "checks": { "total": 12, "failed": 0, "pending": 0, "complete": true },
        "conflicting": false,
        "changes_requested": false,
        "unresolved": 0,
    });
    let fields = pull.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    pull
}

fn draw(state: &str, pulls: &[Json]) -> RailPanel {
    prs_ready_panel(&json!({ "state": state, "pulls": pulls })).unwrap()
}

fn rows(panel: &RailPanel, at: usize) -> &[RailListItem] {
    match &panel.body[at] {
        RailComponent::List { items, .. } => items,
        other => panic!("{other:?}"),
    }
}

fn values(panel: &RailPanel, at: usize) -> Vec<(&str, &str, RailTone)> {
    rows(panel, at)[1..]
        .iter()
        .map(|row| (&*row.title, row.value.as_deref().unwrap(), row.dot))
        .collect()
}

fn progress(panel: &RailPanel) -> (u64, u64) {
    let bar = panel.below_header.as_ref().unwrap();
    (bar.value.unwrap(), bar.max)
}

#[test]
fn each_pull_request_has_the_same_rows() {
    let panel = draw(
        "on",
        &[
            pull(1, json!({ "score": 5 })),
            pull(
                2,
                json!({
                    "checks": { "total": 10, "failed": 2, "pending": 3, "complete": true },
                    "conflicting": true, "score": 3,
                }),
            ),
            pull(3, json!({ "checks": null })),
            pull(4, json!({ "state": "merged" })),
            pull(5, json!({ "state": "closed" })),
        ],
    );
    assert_eq!(panel.id, sheprd_chat_protocol::prs_ready::PANEL_ID);
    assert!(panel.pinned);
    assert_eq!(progress(&panel), (2, 4), "a closed one does not count");
    assert_eq!(
        values(&panel, 0),
        [
            ("CI", "12 passed", RailTone::Success),
            ("Review", "5/5", RailTone::Success),
            ("Conflicts", "None", RailTone::Success),
        ]
    );
    assert_eq!(
        values(&panel, 1),
        [
            ("CI", "2 of 10 failed, 3 running", RailTone::Danger),
            ("Review", "3/5", RailTone::Warning),
            ("Conflicts", "Yes", RailTone::Danger),
        ]
    );
    assert!(values(&panel, 2).iter().all(|row| row.1 == "Looking…"));
    let badge = |at: usize| rows(&panel, at)[0].badge.as_ref().unwrap().text.as_str();
    assert_eq!(
        [0, 1, 2, 3, 4].map(badge),
        ["Ready", "Not ready", "Not ready", "Merged", "Closed"]
    );
    let RailComponent::Actions { buttons } = panel.body.last().unwrap() else {
        panic!("no stop button");
    };
    assert_eq!(buttons.len(), 1);
    assert!(matches!(&buttons[0].action, RailAction::Send { prompt }
        if prompt.contains("sheprd chat rail prs-ready stop")));
}

#[test]
fn the_panel_says_how_far_the_work_is() {
    use sheprd_chat_protocol::prs_ready::State;
    for (name, state) in [
        ("on", State::On),
        ("done", State::Done),
        ("stopped", State::Stopped),
    ] {
        assert_eq!(State::of(&[draw(name, &[])]), Some(state));
    }
    assert_eq!(State::of(&[]), None);
}

#[test]
fn only_what_the_agent_can_fix_holds_a_pull_request_back() {
    let ready = |more| progress(&draw("on", &[pull(1, more)])).0 == 1;
    assert!(ready(json!({})));
    assert!(ready(json!({ "decision": "REVIEW_REQUIRED" })));
    for more in [
        json!({ "changes_requested": true }),
        json!({ "score": 4 }),
        json!({ "score": 5, "unresolved": 1 }),
        json!({ "conflicting": true }),
        json!({ "error": "offline" }),
        json!({ "checks": { "total": 100, "failed": 0, "pending": 0, "complete": false } }),
        json!({ "checks": { "total": 0, "failed": 0, "pending": 0, "complete": true } }),
    ] {
        assert!(!ready(more.clone()), "{more}");
    }
    // Without any CI, the agent's word counts.
    let none = json!({ "checks": { "total": 0, "failed": 0, "pending": 0, "complete": true } });
    assert_eq!(progress(&draw("done", &[pull(1, none)])), (1, 1));
}

#[test]
fn open_conversations_show_beside_the_score() {
    let review = |more| values(&draw("on", &[pull(1, more)]), 0)[1].1.to_owned();
    assert_eq!(review(json!({ "unresolved": 1 })), "1 open conversation");
    let both = json!({ "unresolved": 3, "score": 5, "decision": "APPROVED" });
    assert_eq!(review(both), "5/5, 3 open conversations");
}

#[test]
fn a_full_panel_is_valid_and_done_offers_each_merge() {
    let pulls: Vec<Json> = (1..=MAX_WATCHES as u64)
        .map(|number| {
            pull(
                number,
                json!({
                    "name": format!("{}/{}#{number}", "o".repeat(39), "r".repeat(100)),
                    "error": "e".repeat(120),
                }),
            )
        })
        .collect();
    draw("on", &pulls);
    let merges = draw("done", &pulls)
        .body
        .iter()
        .filter_map(|part| match part {
            RailComponent::Actions { buttons } => Some(buttons.clone()),
            _ => None,
        })
        .flatten()
        .filter(|button| button.is_live() && !button.when.is_empty())
        .count();
    assert_eq!(merges, MAX_WATCHES);
}

#[test]
fn no_pull_request_and_stopped_still_draw() {
    let empty = draw("on", &[]);
    assert!(empty.below_header.is_none());
    assert!(matches!(empty.body[0], RailComponent::Text { .. }));
    let stopped = draw("stopped", &[pull(1, json!({}))]);
    assert!(!stopped.pinned);
    assert_eq!(stopped.badge.unwrap().text, "Stopped");
    assert_eq!(stopped.body.len(), 1, "no button left");
}
