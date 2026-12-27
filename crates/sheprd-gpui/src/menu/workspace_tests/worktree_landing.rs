use super::*;
use crate::{
    teleport::AgentKind,
    worktree_landing::{Landing, Remembered},
};

/// The dialog offers the landing chosen last.
#[gpui::test]
fn new_worktrees_offer_and_remember_the_last_landing(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        Remembered::record(Landing::Agent(AgentKind::Claude), cx);
        view.update(cx, |view, cx| {
            let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.workspaces = sidebar::layout_tests::snapshot(7).workspaces;
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            // A bare socket names no host to start agents on.
            assert!(view.menu.landing.is_none());
            view.dismiss_menu(window, cx);
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            let picker = view.menu.landing.as_mut().unwrap();
            assert_eq!(picker.chosen, Landing::Agent(AgentKind::Claude));
            // The terminal is always offered, so starting no agent is a pick too.
            assert!(picker.choose(
                Landing::Terminal,
                crate::menu::worktree_backend::Backend::HERDR
            ));
        });
        // Choosing alone remembers nothing: only a created checkout does
        // (`creations/tests.rs`).
        assert_eq!(Remembered::landing(cx), Landing::Agent(AgentKind::Claude));
    });
}

/// Opening an existing checkout keeps whatever it runs, and its choice.
#[gpui::test]
fn opening_a_worktree_neither_lands_nor_remembers(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        Remembered::record(Landing::Agent(AgentKind::Codex), cx);
        view.update(cx, |view, cx| {
            let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.workspaces = sidebar::layout_tests::snapshot(7).workspaces;
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::OpenWorktree, window, cx);
            assert!(view.menu.landing.is_none());
        });
        assert_eq!(Remembered::landing(cx), Landing::Agent(AgentKind::Codex));
    });
}
