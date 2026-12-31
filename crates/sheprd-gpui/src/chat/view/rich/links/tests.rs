#![allow(clippy::unwrap_used)]
use super::*;
use core::prelude::v1::test;

#[test]
fn a_remote_styled_link_shows_its_path_once_and_keeps_web_links() {
    let blocks = crate::chat::rich::parse(
        "[Changes **and** `details`](/tmp/file.md) and [web](https://example.org).",
        &mut Visuals::default(),
    )
    .unwrap();
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("paragraph")
    };
    let shown = remote_content(content);
    let visible: String = shown
        .iter()
        .filter_map(|part| match part {
            Inline::Text(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(visible, "Changes and details (/tmp/file.md) and web.");
    assert!(
        shown
            .iter()
            .any(|part| matches!(part, Inline::Text(text, style)
        if text == "and" && style.bold && style.link.is_none()))
    );
    assert!(
        shown
            .iter()
            .any(|part| matches!(part, Inline::Text(text, style)
        if text == "details" && style.code && style.link.is_none()))
    );
    let web = shown.iter().find_map(|part| match part {
        Inline::Text(text, style) if text == "web" => style.link.as_deref(),
        _ => None,
    });
    assert_eq!(
        web,
        Some("https://example.org/"),
        "the existing URL parser canonicalizes a host-only address"
    );
    assert!(
        content
            .iter()
            .any(|part| matches!(part, Inline::Text(_, style)
        if style.link.as_deref() == Some("/tmp/file.md"))),
        "local source remains unchanged"
    );
}

#[test]
fn separated_remote_links_each_keep_their_destination() {
    let blocks = crate::chat::rich::parse(
        "[First](/tmp/file.md) then [second](/tmp/file.md)",
        &mut Visuals::default(),
    )
    .unwrap();
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("paragraph")
    };
    let visible: String = remote_content(content)
        .iter()
        .filter_map(|part| match part {
            Inline::Text(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(visible, "First (/tmp/file.md) then second (/tmp/file.md)");
}

#[test]
fn words_from_someone_else_link_only_to_web_pages() {
    let blocks = crate::chat::rich::parse(
        "[file](/etc/hosts) [screen](sheprd://chat/w1:p1) [there](sheprd://chat/w1:p1?on=studio) [web](https://example.org/a)",
        &mut Visuals::default(),
    )
    .unwrap();
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("paragraph")
    };
    let shown = web_content(content);
    let links: Vec<_> = shown
        .iter()
        .filter_map(|part| match part {
            Inline::Text(_, style) => style.link.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(links, ["https://example.org/a"]);
    let visible: String = shown
        .iter()
        .filter_map(|part| match part {
            Inline::Text(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(visible.contains("file (/etc/hosts)"), "{visible}");
}

#[gpui::test]
fn a_description_opens_web_pages_and_nothing_here(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    let links = view.update(cx, |view, cx| {
        let mut links = Links::new(view, "fixture", cx);
        links.local = true;
        links.mode = Mode::Web;
        links
    });
    for inert in [
        "/etc/hosts",
        "sheprd://chat/w1:p1",
        "sheprd://chat/w1:p1?on=studio",
    ] {
        assert!(!links.opens(inert), "{inert}");
        cx.update(|window, cx| links.open(inert, window, cx));
        assert_eq!(cx.opened_url(), None, "{inert}");
    }
    assert!(links.opens("https://example.org/a"));
    cx.update(|window, cx| links.open("https://example.org/a", window, cx));
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.org/a"));
}
