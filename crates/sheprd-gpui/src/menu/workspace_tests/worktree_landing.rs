use super::*;
use crate::{
    teleport::AgentKind,
    worktree_landing::{Landing, Remembered},
};
use sheprd_chat_protocol::PiProgram;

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

/// The agents on offer were looked up for one pi build, so another one looks
/// at the host again and keeps the choice until it answers.
#[gpui::test]
fn an_open_dialog_follows_the_pi_program(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.workspaces = sidebar::layout_tests::snapshot(7).workspaces;
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
            view.config.chat.pi_program = PiProgram::PiBolt;
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            let pi = Landing::Agent(AgentKind::Pi);
            let picker = view.menu.landing.as_mut().unwrap();
            picker.offer(Ok(vec![AgentKind::Pi]));
            assert!(picker.choose(pi, crate::menu::worktree_backend::Backend::CORE));
            picker.prompt = Some("Fix the login".into());

            view.refresh_landing_pi(cx);
            assert!(!view.menu.landing.as_ref().unwrap().looking());

            view.config.chat.pi_program = PiProgram::Pig;
            view.refresh_landing_pi(cx);
            let picker = view.menu.landing.as_mut().unwrap();
            assert!(picker.looking());
            assert_eq!(picker.chosen, pi);
            assert_eq!(picker.prompt.as_deref(), Some("Fix the login"));
            picker.offer(Ok(Vec::new()));
            assert_eq!(picker.chosen, Landing::Terminal);
        });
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
