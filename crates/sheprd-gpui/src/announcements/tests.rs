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
    store.close(&message("new", 20));
    assert!(store.shown(100).is_none());
    // The closed one left the file: the older one still stays hidden.
    store.file = Some(file(vec![message("old", 10)]));
    assert!(store.shown(100).is_none());
    // A newer one shows.
    store.file = Some(file(vec![message("old", 10), message("newer", 30)]));
    assert_eq!(store.shown(100).unwrap().id, "newer");
}

#[test]
fn an_expired_file_shows_nothing() {
    let store = store(vec![message("a", 10)]);
    assert!(store.shown(1_999).is_some());
    assert!(store.shown(2_000).is_none());
}

#[test]
fn closing_keeps_the_newest_place_only() {
    let mut store = Announcements::default();
    store.close(&message("b", 20));
    store.close(&message("a", 10));
    assert_eq!(store.closed, Some(message("b", 20).closed()));
    store.close(&message("c", 30));
    assert_eq!(store.closed, Some(message("c", 30).closed()));
}

#[test]
fn the_closed_place_survives_a_restart_and_a_damaged_file_closes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(CLOSED_FILE);
    let closed = message("a", 10).closed();
    crate::state_file::write(&path, &closed).unwrap();
    assert_eq!(read_closed(&path), Some(closed));
    std::fs::write(&path, b"{not json").unwrap();
    assert_eq!(read_closed(&path), None);
    assert_eq!(read_closed(&dir.path().join("missing.json")), None);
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
    let path = dir.path().join(CLOSED_FILE);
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
    assert_eq!(
        read_closed(&path).map(|closed| closed.id).as_deref(),
        Some("2026-12-09-notice")
    );
}

#[gpui::test]
fn a_long_title_and_link_leave_close_inside_a_narrow_window(cx: &mut TestAppContext) {
    let mut long = message("long", 0);
    long.title = "W".repeat(sheprd_announcements::MAX_TITLE);
    long.link = Some(sheprd_announcements::Link {
        label: "L".repeat(sheprd_announcements::MAX_LABEL),
        url: "https://sheprd.org/".into(),
    });
    let mut held = file(vec![long]);
    held.expires = u64::MAX;
    cx.update(|cx| Announcements::hold(cx, held, None));
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(640.), px(500.)));
    draw(cx);
    let strip = cx.debug_bounds("sheprd-announcement").unwrap();
    let dismiss = cx.debug_bounds("sheprd-announcement-dismiss").unwrap();
    assert!(
        dismiss.right() <= strip.right() && dismiss.size.width > px(20.),
        "close at {dismiss:?} in {strip:?}"
    );
}

#[gpui::test]
fn clicking_the_text_shows_all_of_it_and_clicking_again_one_line(cx: &mut TestAppContext) {
    let mut long = message("long", 0);
    long.body = format!("{}\nSecond line", "word ".repeat(100));
    let mut held = file(vec![long]);
    held.expires = u64::MAX;
    cx.update(|cx| Announcements::hold(cx, held, None));
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(900.), px(700.)));
    draw(cx);
    let one_line = cx.debug_bounds("sheprd-announcement").unwrap().size.height;

    let text = cx.debug_bounds("sheprd-announcement-text").unwrap();
    cx.simulate_click(text.center(), Default::default());
    draw(cx);
    let expanded = cx.debug_bounds("sheprd-announcement").unwrap().size.height;
    assert!(expanded > one_line * 2., "{one_line:?} -> {expanded:?}");
    let dismiss = cx.debug_bounds("sheprd-announcement-dismiss").unwrap();
    assert!(dismiss.size.width > px(20.));

    let text = cx.debug_bounds("sheprd-announcement-text").unwrap();
    cx.simulate_click(text.center(), Default::default());
    draw(cx);
    assert_eq!(
        cx.debug_bounds("sheprd-announcement").unwrap().size.height,
        one_line
    );
}

#[gpui::test]
fn an_expanded_notice_scrolls_instead_of_outgrowing_a_short_window(cx: &mut TestAppContext) {
    let mut tall = message("tall", 0);
    tall.body = vec!["line"; 60].join("\n");
    let mut held = file(vec![tall]);
    held.expires = u64::MAX;
    cx.update(|cx| Announcements::hold(cx, held, None));
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(640.), px(500.)));
    draw(cx);
    let text = cx.debug_bounds("sheprd-announcement-text").unwrap();
    cx.simulate_click(text.center(), Default::default());
    draw(cx);
    let strip = cx.debug_bounds("sheprd-announcement").unwrap();
    let scroll = cx.debug_bounds("sheprd-announcement-scroll").unwrap();
    assert!(scroll.size.height <= px(160.), "{scroll:?}");
    assert!(strip.size.height < px(250.), "{strip:?}");
}
