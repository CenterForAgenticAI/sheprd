//! "Go to chat" on an agent's card whose chat runs in a saved host's
//! herdr-core, which no Herdr snapshot lists.

use super::*;
use crate::{
    agent_interactions::{
        EscalationLevel, InteractionStore, SourceKey, UpsertInteraction,
        parse::{BlockDirective, parse_block},
    },
    chat::core_pane::key_on,
    i18n::fl,
    sidebar::layout_tests::full_draw,
};
use gpui::Modifiers;
use std::time::Instant;

fn keep(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, terminal: &str) -> String {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let panes = Panes::single(TerminalId::new(terminal).unwrap());
            let folder = format!("/home/me/{terminal}");
            let location = Location::core_terminal(panes, false);
            view.open_kept_workspace(None, Path::new(&folder), location, window, cx)
                .unwrap()
        })
    })
}

/// Shows a card the chat in `terminal` asked for, and presses its button.
fn press(cx: &mut VisualTestContext, terminal: &str) {
    cx.update(|window, cx| {
        let source = SourceKey {
            window_id: Some(window.window_handle().window_id()),
            endpoint_id: Some(REMOTE.into()),
            pane_id: Some(key_on(
                &Host::Remote(scope()),
                &TerminalId::new(terminal).unwrap(),
            )),
        };
        InteractionStore::global(cx).update(cx, |store, _| {
            store.clear_all();
            store.upsert(UpsertInteraction {
                source,
                agent_label: "Claude".into(),
                workspace_label: "api".into(),
                workspace_root: None,
                entry_id: None,
                source_revision: None,
                directive_index: None,
                parsed: parse_block(BlockDirective::Modal, "Which one?", "A or B"),
                display_level: EscalationLevel::WindowModal,
                manual_open: true,
                now: Instant::now(),
                volume: 0,
            });
        });
        full_draw(window, cx).clear(cx);
    });
    let button = cx.debug_bounds("modal-jump").expect("the button is drawn");
    cx.simulate_click(button.center(), Modifiers::default());
}

#[gpui::test]
fn go_to_chat_shows_the_workspace_and_tab_of_a_remote_core_chat(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    let asked = keep(&view, cx, "t1");
    let other = keep(&view, cx, "t2");
    view.read_with(cx, |view, _| {
        assert_eq!(view.kept_in_front(), Some(other.as_str()));
    });

    press(cx, "t1");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.kept_in_front(), Some(asked.as_str()));
        let shown = view.on_screen_chat_panes(cx);
        let key = key_on(&Host::Remote(scope()), &TerminalId::new("t1").unwrap());
        assert_eq!(shown, [key]);
        assert!(view.flash.is_none());
    });

    // A chat no tab holds says so, and nothing moves.
    press(cx, "t9");
    view.read_with(cx, |view, _| {
        assert_eq!(view.kept_in_front(), Some(asked.as_str()));
        let (flash, _) = view.flash.as_ref().expect("a warning");
        assert_eq!(flash.text.to_string(), fl!("library-chat-closed"));
    });
}

#[gpui::test]
fn go_to_chat_switches_to_the_host_the_chat_runs_on(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    let asked = keep(&view, cx, "t1");
    view.update(cx, |view, cx| {
        assert!(view.select_endpoint(crate::endpoint::LOCAL, cx));
        assert_eq!(view.selected_endpoint, 0);
    });

    press(cx, "t1");
    view.read_with(cx, |view, _| {
        assert_eq!(view.selected_endpoint, 1);
        assert_eq!(view.kept_in_front(), Some(asked.as_str()));
    });
}
