#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn pages_only_navigate_to_web_addresses() {
    for allowed in [
        "https://a.test/",
        "http://localhost:3000/x",
        "about:blank",
        "herdr-preview://localhost/index.html",
    ] {
        assert!(navigable(allowed), "{allowed}");
    }
    for denied in [
        "file:///etc/passwd",
        "vscode://file/x",
        "mailto:a@b.test",
        "data:text/html,x",
        "herdr-preview://elsewhere/x",
    ] {
        assert!(!navigable(denied), "{denied}");
    }
}

#[test]
fn a_chat_page_stays_on_its_local_page() {
    let chat = Source::Tab(TabId::panel(1));
    let tab = Source::Tab(TabId::test(1));
    assert!(!allows_new_window(chat));
    assert!(allows_new_window(tab));
    for allowed in ["about:blank", "herdr-preview://localhost/index.html"] {
        assert!(navigable_from(chat, allowed), "{allowed}");
    }
    for denied in [
        "https://a.test/?leak=1",
        "http://localhost:3000/x",
        "https://herdr-preview.localhost.evil.com/leak",
        "https://herdr-preview.localhost:8443/leak",
    ] {
        assert!(!navigable_from(chat, denied), "{denied}");
        assert!(navigable_from(tab, denied), "{denied}");
    }
}

#[test]
fn page_reports_are_bounded() {
    let pages = Pages::default();
    for index in 0..EVENT_CAPACITY + 10 {
        report(
            &pages.outbox.sender,
            Event::Title(Source::Tab(TabId::test(0)), index.to_string()),
        );
    }
    assert_eq!(
        std::iter::from_fn(|| pages.next_event()).count(),
        EVENT_CAPACITY
    );
    assert!(pages.next_event().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_capture_returns_false_when_not_embedded() {
    let _wayland = super::super::linux::set_embedded_for_test(false);
    let pages = Pages::default();
    let rect = super::super::annotate::Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 50.0,
    };
    assert!(!pages.capture(TabId::test(1), rect, 1));
}

#[cfg(windows)]
#[test]
fn a_page_closed_while_built_is_not_kept() {
    let mut pages = Pages::default();
    let (kept, closed, gone) = (TabId::test(1), TabId::test(2), TabId::test(3));
    for (number, id) in (1..).zip([kept, closed, gone]) {
        pages.building.insert(id, build(number));
    }
    assert!(pages.is_building(kept));
    // A tab being built is one the window has, so closing or dropping
    // it reaches the build.
    assert_eq!(pages.ids().count(), 3);
    pages.close(closed);
    pages.retain(|id| id != gone);
    assert!(!pages.is_building(closed) && !pages.is_building(gone));
    assert!(pages.finish_building(kept, 1).is_some());
    assert!(pages.finish_building(closed, 2).is_none());
    assert!(pages.finish_building(gone, 3).is_none());
    // A build finishes once.
    assert!(pages.finish_building(kept, 1).is_none());
    assert!(!pages.is_building(kept));
}

#[cfg(windows)]
#[test]
fn only_a_tabs_latest_build_is_kept() {
    let mut pages = Pages::default();
    let tab = TabId::test(1);
    // Closed while built, as a changed VS Code server closes its page,
    // then built again: the first build finishing first leaves the
    // second one building.
    pages.building.insert(tab, build(1));
    pages.close(tab);
    pages.building.insert(tab, build(2));
    assert!(pages.finish_building(tab, 1).is_none());
    assert!(pages.is_building(tab));
    assert!(pages.finish_building(tab, 2).is_some());
}

#[cfg(windows)]
#[test]
fn a_page_built_goes_where_it_was_last_sent() {
    let mut pages = Pages::default();
    let tab = TabId::test(1);
    pages.building.insert(tab, build(1));
    let web = |url: &str| Location::Web {
        url: WebUrl::try_from(url).unwrap(),
    };
    pages.load(tab, &web("https://a.test/"));
    pages.load(tab, &web("https://b.test/"));
    let built = pages.finish_building(tab, 1).map(|build| build.location);
    assert_eq!(built, Some(Some(web("https://b.test/"))));
}

#[cfg(windows)]
fn build(number: u64) -> Build {
    Build {
        number,
        location: None,
    }
}

#[cfg(target_os = "macos")]
#[test]
fn popup_reports_wait_for_their_tab() {
    let mut pages = Pages::default();
    let (popup, tab) = (Source::Popup(7), TabId::test(3));
    let title = |text: &str| Event::Title(popup, text.to_owned());
    // A popup no tab adopted reports to no one.
    report(&pages.outbox.sender, title("before"));
    assert!(pages.next_event().is_none());
    pages.adopted.insert(7, tab);
    report(&pages.outbox.sender, title("after"));
    pages
        .outbox
        .closed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(7);
    assert!(
        matches!(pages.next_event(), Some(Event::Title(id, text)) if id == tab && text == "after")
    );
    assert!(matches!(pages.next_event(), Some(Event::Closed(id)) if id == tab));
    // Its tab closing forgets it.
    pages.close(tab);
    report(&pages.outbox.sender, title("gone"));
    assert!(pages.next_event().is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn popup_closes_survive_a_full_queue() {
    let mut pages = Pages::default();
    let tab = TabId::test(4);
    pages.adopted.insert(5, tab);
    for index in 0..EVENT_CAPACITY + 10 {
        report(
            &pages.outbox.sender,
            Event::Title(Source::Popup(5), index.to_string()),
        );
    }
    // A close no tab adopted is forgotten rather than kept.
    pages
        .outbox
        .closed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend([5, 6]);
    let events: Vec<Event> = std::iter::from_fn(|| pages.next_event()).collect();
    assert_eq!(events.len(), EVENT_CAPACITY + 1);
    assert!(matches!(events.last(), Some(Event::Closed(id)) if *id == tab));
    assert!(
        pages
            .outbox
            .closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    );
}

#[cfg(target_os = "macos")]
#[test]
fn tab_reports_skip_unadopted_popups_in_order() {
    let pages = Pages::default();
    let tab = TabId::test(1);
    report(
        &pages.outbox.sender,
        Event::Title(Source::Popup(9), "lost".into()),
    );
    report(
        &pages.outbox.sender,
        Event::Loaded(Source::Tab(tab), "https://a.test/".into()),
    );
    assert!(matches!(pages.next_event(), Some(Event::Loaded(id, _)) if id == tab));
    assert!(pages.next_event().is_none());
}
