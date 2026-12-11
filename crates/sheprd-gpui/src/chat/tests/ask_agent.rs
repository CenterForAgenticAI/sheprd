//! Handing a search that found nothing to an agent ([`crate::finder`]).

use super::start::local_window;
use crate::{
    SheprdWindow,
    chat::{StartError, brief::FILE_ENV},
    palette::Filter,
    sidebar::layout_tests::{fixture_window, full_draw},
    window::MockPeer,
};
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use serde_json::Value;
use sheprd_chat_protocol::{Agent, find::Find};

/// A window on a local daemon with Codex installed, and that daemon.
fn window(cx: &mut TestAppContext) -> (MockPeer, Entity<SheprdWindow>, &mut VisualTestContext) {
    let peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(900.), px(700.)));
    cx.update(|_, cx| {
        crate::bind_keys(cx);
        view.update(cx, |view, cx| {
            local_window(view, &peer, cx);
            view.chats.program_finds = true;
            let id = view.endpoints[view.selected_endpoint].id.clone();
            view.chats.agents.record(&id, vec![Agent::Codex]);
        })
    });
    (peer, view, cx)
}

/// What the started chat's program is handed.
fn handed(peer: &mut MockPeer) -> (Value, Find) {
    let tab = peer.request();
    assert_eq!(tab["method"], "tab.create");
    let file = tab["params"]["env"][FILE_ENV].as_str().unwrap().to_owned();
    let find = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    std::fs::remove_file(file).unwrap();
    (tab, find)
}

#[gpui::test]
fn a_sidebar_search_without_matches_goes_to_an_agent_once(cx: &mut TestAppContext) {
    let (mut peer, view, cx) = window(cx);
    cx.executor().allow_parking();
    cx.update(|window, cx| {
        let focus = view.read(cx).sidebar_search.focus(cx);
        window.focus(&focus, cx);
        full_draw(window, cx).clear(cx);
    });
    cx.simulate_input("analyrics");
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("sidebar-search-ask").is_some());
    cx.simulate_keystrokes("enter");
    // Said at once, before the file is written or the daemon answers.
    view.read_with(cx, |view, _| {
        assert!(view.flash.is_some());
    });
    cx.run_until_parked();
    let (tab, find) = handed(&mut peer);
    assert_eq!(tab["params"]["focus"], true, "the person watches it look");
    assert_eq!(
        find.prompt,
        "Find “analyrics”. I searched Sheprd and nothing matched."
    );
    assert!(
        find.places.contains("sheprd://workspace/"),
        "{}",
        find.places
    );
    view.read_with(cx, |view, _| {
        assert!(!view.finder_starting);
        assert!(view.chats.brief.is_none());
        assert!(view.chat_starting());
    });
}

#[gpui::test]
fn the_palette_asks_with_enter_when_empty_and_alt_enter_when_not(cx: &mut TestAppContext) {
    for (query, selector, key) in [
        ("zzqqxxyy", "palette-ask-agent", "enter"),
        ("a", "palette-ask-more", "alt-enter"),
    ] {
        let (mut peer, view, cx) = window(cx);
        cx.executor().allow_parking();
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.open_palette(Filter::All, window, cx));
        });
        cx.simulate_input(query);
        cx.run_until_parked();
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let (_, find) = handed(&mut peer);
        assert!(find.prompt.contains(query), "{}", find.prompt);
        view.read_with(cx, |view, _| assert!(view.menu.palette.is_none()));
    }
}

#[gpui::test]
fn a_program_that_cannot_look_is_refused_and_leaves_no_file(cx: &mut TestAppContext) {
    let (_peer, view, cx) = window(cx);
    let brief = crate::chat::brief::Brief::find(&Find::default()).unwrap();
    assert_eq!(brief.option(), "--find-file");
    let file = brief.file.clone();
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.chats.program_finds = false;
            view.chats.brief = Some(brief.clone());
            assert!(matches!(
                view.start_chat(Agent::Codex, None, None),
                Err(StartError::FindUnsupported)
            ));
            view.chats.brief = None;
        })
    });
    brief.discard();
    assert!(!file.exists());
}
