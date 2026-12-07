use super::*;
use crate::control::protocol::hosts::{CapacityRange, Reply};
use std::time::{Duration, UNIX_EPOCH};

/// Tests install no history: the reply says so, still in the range's steps.
#[gpui::test]
fn capacity_answers_in_the_ranges_steps_and_says_when_nothing_is_kept(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let now = UNIX_EPOCH + Duration::from_secs(1_800 * 1_000_000 + 600);
    let response =
        cx.update(|_, cx| super::super::capacity::reply(view.read(cx), CapacityRange::Week, now));
    let Response::Host {
        reply: Reply::Capacity(capacity),
    } = response
    else {
        panic!("{response:?}");
    };
    assert_eq!(capacity.range, CapacityRange::Week);
    assert_eq!(capacity.step_seconds, 4 * 3600);
    // The steps end with the half hour now falls in.
    assert_eq!(capacity.end, 1_800 * 1_000_001);
    assert!(capacity.hosts.is_empty());
    assert_eq!(
        capacity.note.as_deref(),
        Some("This app keeps no capacity history")
    );
}
