#![allow(clippy::unwrap_used)]

use super::*;

fn entries(at: i64) -> Vec<Entry> {
    [
        Event::Active { window: None },
        Event::Place {
            window: 1,
            place: Place {
                shows: "terminal".into(),
                label: Some("fix\u{1b}[31m login".into()),
                folder: Some("/src/app".into()),
                ..Place::default()
            },
        },
        Event::Command {
            window: 1,
            name: "NewTab".into(),
        },
    ]
    .into_iter()
    .zip(at..)
    .map(|(event, at)| Entry { at, event })
    .collect()
}

#[test]
fn shows_a_day_by_kind_and_newest() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    let at = Local::now().timestamp_millis();
    let date = day::day_of(at).unwrap();
    day::append(&dir, &entries(at)).unwrap();

    let all = show(&dir, date, &[], None).unwrap();
    assert_eq!(all.json["entries"].as_array().unwrap().len(), 3);
    assert!(all.text.contains("in another app"), "{}", all.text);
    // Another program names a workspace; its escapes never reach the shell.
    assert!(all.text.contains("terminal  fix[31m login  /src/app"));

    let newest = show(&dir, date, &[], Some(1)).unwrap();
    assert!(newest.text.ends_with("NewTab"), "{}", newest.text);
    let places = show(&dir, date, &["place"], None).unwrap();
    assert_eq!(places.json["entries"].as_array().unwrap().len(), 1);
    let none = show(&dir, date, &["pull"], None).unwrap();
    assert_eq!(none.status, crate::control::client::exit::NOTHING);

    let listed = list(&dir).unwrap();
    assert_eq!(listed.json["days"][0]["date"], date.to_string());
}

#[test]
fn an_empty_day_says_how_to_turn_it_on() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    for output in [
        show(&dir, "2026-12-30".parse().unwrap(), &[], None).unwrap(),
        list(&dir).unwrap(),
    ] {
        assert_eq!(output.status, crate::control::client::exit::NOTHING);
        assert!(output.text.contains("day_journal.enabled true"));
    }
}
