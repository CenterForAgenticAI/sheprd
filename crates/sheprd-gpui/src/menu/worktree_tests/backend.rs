use super::*;
use sheprd_backend::WorktreeBackend as Backend;

#[gpui::test]
fn worktree_backend_clicks_are_scoped_to_the_dialog(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    cx.update(|_, cx| view.update(cx, |view, _| view.config.features.acp_chats = true));
    open_dialog(&view, cx, false, Tab::New);
    let selected = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).worktree_backend());
    assert_eq!(selected(cx), Backend::HERDR);
    // A build without tmux does not show the choice at all.
    assert_eq!(
        cx.debug_bounds("worktree-backend-tmux").is_some(),
        cfg!(feature = "tmux")
    );
    for (choice, selector) in [
        (Backend::CORE, "worktree-backend-Herdr 2"),
        (Backend::T3, "worktree-backend-T3 Code"),
        (Backend::TMUX, "worktree-backend-tmux"),
        (Backend::HERDR, "worktree-backend-Herdr 1"),
    ] {
        if choice == Backend::TMUX && !cfg!(feature = "tmux") {
            continue;
        }
        let tile = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(tile.center(), gpui::Modifiers::none());
        draw(cx);
        assert_eq!(selected(cx), choice);
    }
    let core = cx.debug_bounds("worktree-backend-Herdr 2").unwrap();
    cx.simulate_click(core.center(), gpui::Modifiers::none());
    open_dialog(&view, cx, false, Tab::New);
    assert_eq!(selected(cx), Backend::HERDR);
}

#[gpui::test]
fn worktree_backend_only_uses_daemon_paths_on_the_verified_host(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    open_dialog(&view, cx, false, Tab::New);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            assert_eq!(
                view.creation_checkout().unwrap(),
                sidebar::layout_tests::REPO_KEY.trim_end_matches("/.git")
            );
            view.live.local_daemon_peer = false;
            assert!(view.creation_checkout().is_err());
        })
    });
}

#[gpui::test]
fn the_backend_last_created_on_is_offered_next_time(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    open_dialog(&view, cx, false, Tab::New);
    let selected = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).worktree_backend());
    let remembered = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| crate::worktree_landing::Remembered::backend(cx))
    };
    let submit = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| view.update(cx, |view, cx| view.submit_workspace_dialog(window, cx)))
    };
    // Herdr 1's request cannot be sent without a connection, so nothing was
    // created and nothing is remembered.
    assert_eq!(selected(cx), Backend::HERDR);
    submit(cx);
    assert!(cx.update(|_, cx| view.read(cx).menu.error.is_some()));
    assert_eq!(remembered(cx), None);
    // Picking a backend alone remembers nothing either.
    let core = cx.debug_bounds("worktree-backend-Herdr 2").unwrap();
    cx.simulate_click(core.center(), gpui::Modifiers::none());
    assert_eq!(selected(cx), Backend::CORE);
    assert_eq!(remembered(cx), None);
    open_dialog(&view, cx, false, Tab::New);
    assert_eq!(selected(cx), Backend::HERDR);
    // Creating on Herdr 2 does, and the next dialog offers it first.
    let core = cx.debug_bounds("worktree-backend-Herdr 2").unwrap();
    cx.simulate_click(core.center(), gpui::Modifiers::none());
    submit(cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert!(view.menu.error.is_none(), "{:?}", view.menu.error);
        assert!(view.menu.creation.is_some());
    });
    assert_eq!(remembered(cx), Some(Backend::CORE));
    open_dialog(&view, cx, false, Tab::New);
    assert_eq!(selected(cx), Backend::CORE);
    // A choice in the dialog still wins over the remembered one.
    let herdr = cx.debug_bounds("worktree-backend-Herdr 1").unwrap();
    cx.simulate_click(herdr.center(), gpui::Modifiers::none());
    assert_eq!(selected(cx), Backend::HERDR);
}

#[gpui::test]
fn a_remembered_backend_the_host_cannot_run_falls_back(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    let selected = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).worktree_backend());
    cx.update(|_, cx| {
        crate::worktree_landing::Remembered::record_backend(Backend::T3, cx);
        view.update(cx, |view, _| view.config.features.acp_chats = false);
    });
    // T3 Code needs chats, so the dialog offers this workspace's default.
    open_dialog(&view, cx, false, Tab::New);
    assert_eq!(selected(cx), Backend::HERDR);
    cx.update(|_, cx| view.update(cx, |view, _| view.config.features.acp_chats = true));
    open_dialog(&view, cx, false, Tab::New);
    assert_eq!(selected(cx), Backend::T3);
    // A computer without Herdr 1 cannot create on it.
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            assert!(view.worktree_backend_serves(Backend::HERDR, None));
            view.live.missing_installation = true;
            assert!(!view.worktree_backend_serves(Backend::HERDR, None));
            assert!(view.worktree_backend_serves(Backend::CORE, None));
            assert_eq!(
                view.worktree_backend_serves(Backend::TMUX, None),
                cfg!(feature = "tmux")
            );
        })
    });
}

#[gpui::test]
fn cli_worktree_backend_prefers_newer_space_backend_while_preserving_t3(
    cx: &mut gpui::TestAppContext,
) {
    use crate::worktree_landing::Remembered;
    use sheprd_backend::TerminalBackend;
    use sheprd_session::Keeper;

    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|_, cx| {
        // Worktree on Herdr 1 followed by space on Herdr 2 -> Herdr 2 wins.
        Remembered::record_backend(Backend::HERDR, cx);
        Remembered::record_space_backend(TerminalBackend::Core, cx);
        view.update(cx, |view, cx| {
            assert_eq!(view.cli_worktree_backend(Keeper::Herdr1, cx), Backend::CORE);
        });
        // Worktree on T3 followed by space on Herdr 2 -> T3 is preserved for worktrees
        // when ACP chats are enabled, while falling back to Herdr 2 when disabled.
        Remembered::record_backend(Backend::T3, cx);
        Remembered::record_space_backend(TerminalBackend::Core, cx);
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            assert_eq!(view.cli_worktree_backend(Keeper::Herdr1, cx), Backend::T3);
            view.config.features.acp_chats = false;
            assert_eq!(view.cli_worktree_backend(Keeper::Herdr1, cx), Backend::CORE);
        });
        // Remembered tmux on an unprobed host asks for a tmux probe instead of
        // silently skipping tmux forever; once confirmed available, tmux wins;
        // once confirmed unavailable, it falls back cleanly until failure expires.
        Remembered::record_backend(Backend::TMUX, cx);
        Remembered::record_space_backend(TerminalBackend::Tmux, cx);
        view.update(cx, |view, cx| {
            assert_eq!(
                view.cli_worktree_needs_tmux_probe(Keeper::Herdr1, cx),
                cfg!(feature = "tmux")
            );
            view.core_terminals
                .record_tmux_state(&crate::core_terminals::Host::Local, false);
            assert!(!view.cli_worktree_needs_tmux_probe(Keeper::Herdr1, cx));
            assert_ne!(view.cli_worktree_backend(Keeper::Herdr1, cx), Backend::TMUX);
            #[cfg(feature = "tmux")]
            {
                view.core_terminals
                    .expire_tmux_failure_for_test(&crate::core_terminals::Host::Local);
                assert!(view.cli_worktree_needs_tmux_probe(Keeper::Herdr1, cx));
                view.core_terminals
                    .record_tmux_state(&crate::core_terminals::Host::Local, true);
                assert!(!view.cli_worktree_needs_tmux_probe(Keeper::Herdr1, cx));
                assert_eq!(view.cli_worktree_backend(Keeper::Herdr1, cx), Backend::TMUX);
            }
        });
    });
}
