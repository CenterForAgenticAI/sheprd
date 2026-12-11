//! Which message the desktop shows, keeping closed ones closed, and the
//! strip in a window: drawn under the header, and gone at once when closed.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::sidebar::layout_tests::fixture_window;
use gpui::{TestAppContext, VisualTestContext, px, size};
use sheprd_announcements::Level;

fn message(id: &str, published: u64) -> Message {
    Message {
        id: id.into(),
        published,
        expires: None,
        level: Level::Warning,
        title: format!("Title {id}"),
        body: "Body text".into(),
        link: None,
        platforms: None,
        min_version: None,
        max_version: None,
    }
}

fn file(messages: Vec<Message>) -> File {
    File {
        serial: 1,
        expires: 2_000,
        messages,
    }
}

fn store(messages: Vec<Message>) -> Announcements {
    Announcements {
        file: Some(file(messages)),
        ..Announcements::default()
    }
}

#[test]
fn shows_the_newest_until_closed_and_never_an_older_one_instead() {
    let mut store = store(vec![message("old", 10), message("new", 20)]);
    assert_eq!(store.shown(100).unwrap().id, "new");
    store.close("new");
    assert!(store.shown(100).is_none());
}

#[test]
fn an_expired_file_shows_nothing() {
    let store = store(vec![message("a", 10)]);
    assert!(store.shown(1_999).is_some());
    assert!(store.shown(2_000).is_none());
}

#[test]
fn closed_ids_are_kept_once_newest_last_and_capped() {
    let mut store = Announcements::default();
    for index in 0..MAX_DISMISSED + 5 {
        store.close(&format!("id-{index}"));
    }
    store.close("id-10");
    assert_eq!(store.dismissed.len(), MAX_DISMISSED);
    assert_eq!(store.dismissed.last().unwrap(), "id-10");
    assert_eq!(
        store.dismissed.iter().filter(|id| *id == "id-10").count(),
        1
    );
    assert!(!store.dismissed.contains(&"id-0".to_owned()));
}

#[test]
fn closed_ids_survive_a_restart_and_a_damaged_file_closes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DISMISSED_FILE);
    crate::state_file::write(&path, &["a", "b"]).unwrap();
    assert_eq!(read_dismissed(&path), ["a", "b"]);
    std::fs::write(&path, b"{not json").unwrap();
    assert!(read_dismissed(&path).is_empty());
    assert!(read_dismissed(&dir.path().join("missing.json")).is_empty());
}

#[test]
fn an_unsigned_download_is_refused() {
    let bytes = br#"{"kind":"sheprd-announcements","version":1,"serial":1,"expires":99999999999,"messages":[]}"#;
    assert!(matches!(
        fetch::take(bytes, None, Some(&[7; 64]), None),
        Err(Error::Refused(sheprd_announcements::Error::Unsigned))
    ));
}

/// GPUI double-buffers debug bounds; draw both buffers before asking.
fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

#[gpui::test]
fn the_strip_shows_under_the_header_and_closing_it_hides_it_and_keeps_it_closed(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DISMISSED_FILE);
    let mut shown = message("2026-12-09-notice", 0);
    shown.expires = None;
    let mut held = file(vec![shown]);
    held.expires = u64::MAX;
    cx.update(|cx| Announcements::hold(cx, held, Some(path.clone())));
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(900.), px(700.)));
    draw(cx);
    let strip = cx.debug_bounds("sheprd-announcement").unwrap();
    assert!(cx.debug_bounds("sheprd-announcement-title").is_some());
    assert!(cx.debug_bounds("sheprd-announcement-body").is_some());
    // Full width, at the top.
    assert!(strip.size.width > px(850.) && strip.top() < px(80.));

    let dismiss = cx.debug_bounds("sheprd-announcement-dismiss").unwrap();
    cx.simulate_click(dismiss.center(), Default::default());
    draw(cx);
    assert!(cx.debug_bounds("sheprd-announcement").is_none());
    cx.run_until_parked();
    assert_eq!(read_dismissed(&path), ["2026-12-09-notice"]);
}
