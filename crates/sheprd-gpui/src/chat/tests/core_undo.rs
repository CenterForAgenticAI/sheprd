//! A Herdr 2 chat closes and reopens without a Herdr 1 connection.
use super::*;
use crate::{
    SheprdWindow,
    browser::{Location, Pick, Store, TabId},
    config::UndoCloseTab,
    core_terminals::{Host, Purpose, panes::Panes},
    sidebar::layout_tests::fixture_window,
};
use gpui::{Context, TestAppContext, Window};
use sheprd_backend::TerminalId;
use sheprd_chat_protocol::SessionInfo;
use std::path::Path;

const ENDPOINT: &str = "0123456789abcdef0123456789abcdef";
const SESSION: &str = "b745937a-46f1-4782-b2c8-4c76ca80c547";

fn set_session(view: &mut SheprdWindow, session: &str, seq: u64) {
    let pane = view.chats.pane_mut("core:t1").unwrap();
    let mut transcript = Transcript::new("Antigravity");
    transcript.entries = vec![agent(1, "Ready.")];
    transcript.status = Status::Idle;
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some("/repo/api".into()),
        id: session.into(),
        title: None,
    });
    pane.session
        .receive(ServerMessage::Snapshot {
            cursor: cursor(1, seq),
            transcript: Box::new(transcript),
        })
        .unwrap();
}

fn fixture(
    cx: &mut TestAppContext,
    check: impl FnOnce(&mut SheprdWindow, TabId, &mut Window, &mut Context<SheprdWindow>),
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            view.config.features.acp_chats = true;
            view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
            view.core_terminals.pause_spawns_for_test();
            view.refresh_core_session(cx);
            let panes = Panes::single(TerminalId::new("t1").unwrap());
            view.open_kept_workspace(
                None,
                Path::new("/repo"),
                Location::core_terminal(panes.clone(), false),
                window,
                cx,
            )
            .unwrap();
            let tab = view.browser_tab_ids(cx)[0];
            let info = core_panes::info("t1", Some(ENDPOINT));
            let targets = core_pane::targets([&info]);
            view.core_terminals
                .show_for_test(tab, panes, false, vec![info]);
            view.chats.set_selected_route(Some(Route::Local));
            view.chats
                .reconcile(targets, Instant::now(), &mut |_, _, _| Err(Error::Closed));
            view.chats
                .pane_mut("core:t1")
                .unwrap()
                .session
                .receive(welcome())
                .unwrap();
            set_session(view, SESSION, 1);
            view.config.undo_close_tab = UndoCloseTab {
                enabled: true,
                window: Duration::from_secs(10),
            };
            check(view, tab, window, cx)
        })
    });
}

fn click_undo(view: &mut SheprdWindow, window: &mut Window, cx: &mut Context<SheprdWindow>) {
    let flash = &view.flash.as_ref().unwrap().0;
    assert!(!flash.sticky);
    let action = flash.action.clone().unwrap();
    assert!(matches!(
        action,
        crate::window::FlashAction::UndoChat { .. }
    ));
    action.run(view, window, cx);
    assert!(view.flash.is_none());
}

#[gpui::test]
fn undo_returns_the_same_live_chat_even_as_the_last_tab(cx: &mut TestAppContext) {
    fixture(cx, |view, tab, window, cx| {
        let group = view.active_group().unwrap();
        view.close_group_tab(group, window, cx);
        view.settle_groups(window, cx);
        assert!(view.group_tabs(group, cx).is_empty());
        assert!(cx.global::<Store>().get(tab).is_some());
        view.poll_undo_close(cx);
        click_undo(view, window, cx);
        assert!(view.group_shows(&Pick::Page(tab)));
        assert!(Store::update(cx, Store::take_ending).is_empty());
        assert!(view.core_terminals.last_wanted_for_test().is_none());
    });
}

#[gpui::test]
fn quitting_during_undo_dispatches_the_close_without_another_tick(cx: &mut TestAppContext) {
    fixture(cx, |view, tab, window, cx| {
        view.close_strip_tab(Pick::Page(tab), window, cx);
        assert!(cx.global::<Store>().get(tab).is_some());
        view.flush_undo_close(cx).detach();
        assert!(cx.global::<Store>().get(tab).is_none());
        assert!(!cx.global::<Store>().has_ending());
        // The fixture is disconnected. Dispatch routes the kill into the
        // shared retry queue so another window can finish it.
        assert_eq!(
            view.core_terminals.unended_for_test(),
            [(Host::Local, TerminalId::new("t1").unwrap())]
        );
    });
}

#[gpui::test]
fn expiry_resumes_the_latest_session_in_its_own_folder(cx: &mut TestAppContext) {
    fixture(cx, |view, tab, window, cx| {
        let key = view.browser_key().unwrap();
        view.config.undo_close_tab.window = Duration::ZERO;
        view.close_strip_tab(Pick::Page(tab), window, cx);
        set_session(view, "later-session", 2);
        view.poll_undo_close(cx);
        assert!(cx.global::<Store>().get(tab).is_none());
        assert_eq!(
            Store::update(cx, Store::take_ending),
            vec![(Host::Local, TerminalId::new("t1").unwrap())]
        );
        view.config.features.acp_chats = false;
        view.reopen_closed_tab(window, cx);
        assert!(cx.global::<Store>().peek_closed(&key.0, &key.1).is_some());
        view.config.features.acp_chats = true;
        view.reopen_closed_tab(window, cx);
        assert!(cx.global::<Store>().peek_closed(&key.0, &key.1).is_none());
        let (purpose, spawn) = view.core_terminals.last_wanted_for_test().unwrap();
        assert!(matches!(purpose, Purpose::Tab{workspace,focus:true,..} if workspace==&key.1));
        assert_eq!(spawn.cwd.as_deref(), Some(Path::new("/repo/api")));
        assert!(
            spawn
                .argv
                .windows(2)
                .any(|pair| pair == ["--resume", "later-session"]),
            "{:?}",
            spawn.argv
        );
    });
}

#[gpui::test]
fn with_undo_off_the_chat_still_reopens_after_immediate_close(cx: &mut TestAppContext) {
    fixture(cx, |view, tab, window, cx| {
        view.config.undo_close_tab.enabled = false;
        view.close_user_page(tab, window, cx);
        assert!(cx.global::<Store>().get(tab).is_none());
        click_undo(view, window, cx);
        let (_, spawn) = view.core_terminals.last_wanted_for_test().unwrap();
        assert!(
            spawn
                .argv
                .windows(2)
                .any(|pair| pair == ["--resume", SESSION])
        );
    });
}

#[gpui::test]
fn an_endpoint_replaced_during_undo_is_never_killed(cx: &mut TestAppContext) {
    fixture(cx, |view, tab, window, cx| {
        view.config.undo_close_tab.window = Duration::ZERO;
        view.close_user_page(tab, window, cx);
        view.core_terminals.record_for_test(
            &Host::Local,
            core_panes::info("t1", Some("fedcba9876543210fedcba9876543210")),
        );
        view.poll_undo_close(cx);
        assert!(cx.global::<Store>().get(tab).is_some());
        assert!(Store::update(cx, Store::take_ending).is_empty());
    });
}

#[gpui::test]
fn undoing_a_chat_pane_close_leaves_the_sibling_shell_alone(cx: &mut TestAppContext) {
    fixture(cx, |view, tab, window, cx| {
        let chat = TerminalId::new("t1").unwrap();
        let shell = TerminalId::new("t2").unwrap();
        let mut panes = Panes::single(chat.clone());
        panes
            .split(
                &chat,
                crate::core_terminals::panes::Axis::Row,
                shell.clone(),
            )
            .unwrap();
        view.core_terminals
            .show_for_test(tab, panes, false, vec![core_panes::info("t2", None)]);
        assert!(view.core_pane_command(crate::controls::Command::ClosePane, window, cx));
        assert_eq!(view.core_terminals.tab_terminals(tab), [&shell]);
        click_undo(view, window, cx);
        let (_, spawn) = view.core_terminals.last_wanted_for_test().unwrap();
        assert!(
            spawn
                .argv
                .windows(2)
                .any(|pair| pair == ["--resume", SESSION])
        );
        assert_eq!(view.core_terminals.tab_terminals(tab), [&shell]);
    });
}

#[gpui::test]
fn refocusing_a_hidden_chat_cancels_the_pending_close(cx: &mut TestAppContext) {
    fixture(cx, |view, tab, window, cx| {
        view.config.undo_close_tab.window = Duration::ZERO;
        view.close_user_page(tab, window, cx);
        view.show_browser_tab(tab, window, cx);
        view.poll_undo_close(cx);
        assert!(view.group_shows(&Pick::Page(tab)));
        assert!(Store::update(cx, Store::take_ending).is_empty());
        assert!(!view.undo_tab_close(window, cx));
        assert!(view.flash.is_none());
    });
}
