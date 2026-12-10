//! A finished turn's suggested next message (`::next`): sealed only when
//! there is one, dropped before the pull request when the push does not
//! fit, and the fixture the Swift and Kotlin tests open.

use super::alert::{COMPUTER, fixed_seal, json, open, push, question};
use crate::apns::{alert::Sealed, payload::MAX_PAYLOAD};
use crate::push::{Kind, Notification, Urgency};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::path::PathBuf;

const NEXT: &str = "Commit and open a PR";
const MORE: [&str; 2] = ["Run it 50 times to confirm", "Apply the fix to iOS too"];
const PR: &str = "https://github.com/sheprd-labs/sheprd/pull/1642";

fn finished(next: Option<&str>, pr: Option<&str>) -> Notification {
    finished_with(next.into_iter().collect(), pr)
}

fn finished_with(next: Vec<&str>, pr: Option<&str>) -> Notification {
    Notification {
        body: "Added next-step suggestions to finished pushes.".to_owned(),
        kind: Kind::TurnEnded,
        next: next.into_iter().map(str::to_owned).collect(),
        permission: None,
        title: "Claude finished".to_owned(),
        urgency: Urgency::Normal,
        ..question()
    }
    .with_pr(pr.map(str::to_owned))
}

#[test]
fn a_finished_turn_seals_its_next_step() {
    let sealed = Sealed::new(&finished(Some(NEXT), None), COMPUTER.to_owned(), 0);
    assert_eq!(sealed.next.as_deref(), Some(NEXT));
    let sent = push(sealed, "chat-w1:p2", fixed_seal).unwrap();
    let text = String::from_utf8(sent.body.clone()).unwrap();
    assert!(!text.contains(NEXT), "only inside the seal");
    let opened = json(&open(json(&sent.body)["sealed"].as_str().unwrap()));
    assert_eq!(opened["next"], NEXT);
    // Without one, the key is left out, as older phones expect.
    let plain = Sealed::new(&finished(None, None), COMPUTER.to_owned(), 0);
    let plain = serde_json::to_value(&plain).unwrap();
    assert!(plain.get("next").is_none());
    assert!(plain.get("more").is_none());
}

#[test]
fn the_other_suggestions_travel_after_the_main_one() {
    let three = finished_with([NEXT].into_iter().chain(MORE).collect(), None);
    let sealed = Sealed::new(&three, COMPUTER.to_owned(), 0);
    assert_eq!(sealed.next.as_deref(), Some(NEXT));
    assert_eq!(sealed.more, MORE);
    let one = Sealed::new(&finished(Some(NEXT), None), COMPUTER.to_owned(), 0);
    assert!(serde_json::to_value(&one).unwrap().get("more").is_none());
}

#[test]
fn the_other_suggestions_go_before_the_main_one_does() {
    let crowded = |subtitle: usize| Notification {
        body: String::new(),
        subtitle: "é".repeat(subtitle),
        ..finished_with([NEXT].into_iter().chain(MORE).collect(), None)
    };
    let opened = |subtitle| {
        let sent = push(
            Sealed::new(&crowded(subtitle), COMPUTER.to_owned(), 0),
            "chat-w1:p2",
            fixed_seal,
        )
        .ok()?;
        serde_json::from_slice::<Sealed>(&open(json(&sent.body)["sealed"].as_str()?)).ok()
    };
    let sizes: Vec<usize> = (0..2_000).collect();
    let longest = sizes.partition_point(|&size| opened(size).is_some_and(|s| !s.more.is_empty()));
    let squeezed = opened(longest).expect("still fits without the others");
    assert!(squeezed.more.is_empty());
    assert_eq!(squeezed.next.as_deref(), Some(NEXT));
}

#[test]
fn the_next_step_goes_before_the_pull_request_does() {
    // The longest place that fits a push with a pull request alone.
    let crowded = |subtitle: usize, next: Option<&str>| Notification {
        body: String::new(),
        subtitle: "é".repeat(subtitle),
        ..finished(next, Some(PR))
    };
    let fits = |subtitle| {
        let sealed = Sealed::new(&crowded(subtitle, None), COMPUTER.to_owned(), 0);
        push(sealed, "chat-w1:p2", fixed_seal).is_ok_and(|sent| {
            let opened: Sealed =
                serde_json::from_slice(&open(json(&sent.body)["sealed"].as_str().unwrap()))
                    .unwrap();
            opened.pr.is_some()
        })
    };
    let sizes: Vec<usize> = (0..2_000).collect();
    let longest = sizes.partition_point(|&subtitle| fits(subtitle)) - 1;
    let sent = push(
        Sealed::new(&crowded(longest, Some(NEXT)), COMPUTER.to_owned(), 0),
        "chat-w1:p2",
        fixed_seal,
    )
    .unwrap();
    assert!(sent.body.len() <= MAX_PAYLOAD, "{}", sent.body.len());
    let opened: Sealed =
        serde_json::from_slice(&open(json(&sent.body)["sealed"].as_str().unwrap())).unwrap();
    assert_eq!(opened.next, None);
    assert_eq!(opened.pr.as_deref(), Some(PR));
    // A long body alone is shortened and keeps it.
    let long = Notification {
        body: "é".repeat(5_000),
        ..finished(Some(NEXT), Some(PR))
    };
    let sent = push(
        Sealed::new(&long, COMPUTER.to_owned(), 0),
        "chat-w1:p2",
        fixed_seal,
    )
    .unwrap();
    let opened: Sealed =
        serde_json::from_slice(&open(json(&sent.body)["sealed"].as_str().unwrap())).unwrap();
    assert_eq!(opened.next.as_deref(), Some(NEXT));
}

/// `Fixtures/notify/finished-next.json`: a finished turn with a suggested
/// next message, which the Swift package and the Android app open.
/// `HERDR_UPDATE_FIXTURES=1` rewrites it.
#[test]
fn the_finished_next_step_fixture_opens_to_its_plaintext() {
    fixture("finished-next.json", finished(Some(NEXT), None));
}

/// `Fixtures/notify/finished-nexts.json`: the same with three suggestions.
#[test]
fn the_finished_next_steps_fixture_opens_to_its_plaintext() {
    fixture(
        "finished-nexts.json",
        finished_with([NEXT].into_iter().chain(MORE).collect(), None),
    );
}

fn fixture(name: &str, notification: Notification) {
    let sealed = Sealed::new(&notification, COMPUTER.to_owned(), 1);
    let sent = push(sealed.clone(), "chat-w1:p2", fixed_seal).unwrap();
    let fixture = json!({
        "device_private_key": URL_SAFE_NO_PAD.encode(super::alert::device().to_bytes()),
        "plaintext": sealed,
        "apns": json(&sent.body),
    });
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/notify")
        .join(name);
    if std::env::var_os("HERDR_UPDATE_FIXTURES").is_some() {
        let text = format!("{}\n", serde_json::to_string_pretty(&fixture).unwrap());
        std::fs::write(&path, text).unwrap();
    }
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        fixture,
        expected,
        "{} is out of date; run with HERDR_UPDATE_FIXTURES=1",
        path.display()
    );
    let opened = open(expected["apns"]["sealed"].as_str().unwrap());
    assert_eq!(opened, serde_json::to_vec(&sealed).unwrap());
}
