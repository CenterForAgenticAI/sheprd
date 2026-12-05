#![allow(clippy::unwrap_used)]

use super::{Dialog, OrchestratorView};
use crate::orchestrator::{Request, Timing, view::Look};
use crate::{search_input::SearchInput, teleport::AgentKind};
use gpui::{AppContext, TestAppContext};
use std::sync::Arc;

#[gpui::test]
fn destination_inventory_reconciles_selection_and_ignores_other_hosts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let request = Request {
        target: sheprd_client::ConnectTarget::Local,
        checkout: dir.path().to_string_lossy().into_owned(),
        workspace_id: "w1".into(),
        token: None,
        data_root: Some(dir.path().join("data")),
        azure_store: Default::default(),
        gitlab_store: Default::default(),
        timing: Timing::default(),
    };
    let config = crate::config::Config::default();
    let look = Look {
        theme: crate::config::Theme::default(),
        ui: config.ui,
        mono: config.terminal,
    };
    let (view, cx) = cx.add_window_view(|_, cx| OrchestratorView::with_repo(request, look, cx));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let field = cx.new(SearchInput::new);
            view.dialog = Some(Dialog {
                item: "issue".into(),
                profile: None,
                kind: Some(AgentKind::Claude),
                branch: field.clone(),
                extra: field.clone(),
                model: field,
                picks: Some(Vec::new()),
                offers: Vec::new(),
                mode: None,
                submit_on_picks: false,
                host: Some("remote".into()),
                problem: None,
                review: false,
                chat: false,
            });
            view.select_agent_host(cx);
            assert!(view.dialog.as_ref().unwrap().kind.is_none());
            view.repo_mut().snapshot.installed_endpoint = None;
            view.repo_mut().snapshot.installed = Some(Arc::new(vec![AgentKind::Claude]));
            view.reconcile_agents();
            assert!(view.dialog.as_ref().unwrap().kind.is_none());
            view.repo_mut().snapshot.installed_endpoint = Some("remote".into());
            view.reconcile_agents();
            assert_eq!(view.dialog.as_ref().unwrap().kind, Some(AgentKind::Claude));
            view.repo_mut().snapshot.installed = Some(Arc::new(vec![]));
            view.reconcile_agents();
            assert!(view.dialog.as_ref().unwrap().kind.is_none());
        })
    });
}

#[test]
fn only_a_review_marks_a_profile_that_replaces_the_built_in_prompt() {
    use crate::orchestrator::prompt::Profile;
    let marked = Profile::parse("mine".into(), "review: replace\nBody");
    let plain = Profile::parse("other".into(), "Body");
    assert_eq!(
        super::profile_label(&marked, true),
        crate::i18n::fl!("orchestrator-profile-replaces", name = "mine")
    );
    assert_ne!(super::profile_label(&marked, true), "mine");
    assert_eq!(super::profile_label(&marked, false), "mine");
    assert_eq!(super::profile_label(&plain, true), "other");
}

#[gpui::test]
fn an_empty_model_field_starts_the_agent_with_the_model_last_picked_here(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let field = cx.new(SearchInput::new);
        let mut dialog = Dialog {
            item: "issue".into(),
            profile: None,
            kind: Some(AgentKind::Pi),
            branch: field.clone(),
            extra: field.clone(),
            model: field,
            picks: Some(vec![(
                AgentKind::Pi,
                "github-copilot/claude-opus-5.5".into(),
            )]),
            offers: Vec::new(),
            mode: None,
            submit_on_picks: false,
            host: None,
            problem: None,
            review: false,
            chat: false,
        };
        assert_eq!(
            dialog.picked_model(true),
            Some("github-copilot/claude-opus-5.5")
        );
        // The picks are this computer's: not for a remote tab's host.
        assert_eq!(dialog.picked_model(false), None);
        dialog.kind = Some(AgentKind::Codex);
        assert_eq!(dialog.picked_model(true), None);
        // Nor for another host the dialog starts the agent on.
        dialog.kind = Some(AgentKind::Pi);
        dialog.host = Some("remote".into());
        assert_eq!(dialog.picked_model(true), None);
        assert!(!dialog.awaits_picks(true, ""));
        // Until the picks are read, an empty field waits for them here.
        dialog.host = None;
        dialog.picks = None;
        assert_eq!(dialog.picked_model(true), None);
        assert!(dialog.awaits_picks(true, ""));
        assert!(!dialog.awaits_picks(true, "opus"));
        assert!(!dialog.awaits_picks(false, ""));
    });
}

#[gpui::test]
fn a_chat_is_offered_only_for_this_machines_herdr_1(cx: &mut TestAppContext) {
    use super::Chats;
    use crate::orchestrator::Terminals;
    use sheprd_chat_protocol::Agent;
    let dir = tempfile::tempdir().unwrap();
    let request = Request {
        target: sheprd_client::ConnectTarget::Local,
        checkout: dir.path().to_string_lossy().into_owned(),
        workspace_id: "w1".into(),
        token: None,
        data_root: Some(dir.path().join("data")),
        azure_store: Default::default(),
        gitlab_store: Default::default(),
        timing: Timing::default(),
    };
    let config = crate::config::Config::default();
    let look = Look {
        theme: crate::config::Theme::default(),
        ui: config.ui,
        mono: config.terminal,
    };
    let (view, cx) = cx.add_window_view(|_, cx| OrchestratorView::with_repo(request, look, cx));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let field = cx.new(SearchInput::new);
            view.repo_mut().snapshot.installed =
                Some(Arc::new(vec![AgentKind::Pi, AgentKind::Claude]));
            view.dialog = Some(Dialog {
                item: "issue".into(),
                profile: None,
                kind: Some(AgentKind::Pi),
                branch: field.clone(),
                extra: field.clone(),
                model: field,
                picks: Some(Vec::new()),
                offers: Vec::new(),
                mode: None,
                submit_on_picks: false,
                host: None,
                problem: None,
                review: false,
                chat: true,
            });
            // Without a chat program, the agent starts in its terminal.
            let dialog = view.dialog.as_ref().unwrap();
            assert_eq!(view.dialog_chat(dialog, cx), Ok(None));
            view.set_chats(
                Some(Chats {
                    program: "/app/herdr-acp".into(),
                    choice: Default::default(),
                    env: Default::default(),
                    agents: vec![Agent::Claude],
                }),
                cx,
            );
            // Pi's chat is not allowed, so the dialog picks Claude's.
            let dialog = view.dialog.as_ref().unwrap();
            assert_eq!(dialog.kind, Some(AgentKind::Claude));
            assert!(!view.offers_agent(dialog, AgentKind::Pi));
            assert_eq!(
                view.dialog_chat(dialog, cx).unwrap().unwrap().argv,
                ["/app/herdr-acp", "claude"]
            );
            // Another host, or Herdr 2 here, starts no chat.
            view.dialog.as_mut().unwrap().host = Some("remote".into());
            assert_eq!(
                view.dialog_chat(view.dialog.as_ref().unwrap(), cx),
                Ok(None)
            );
            view.dialog.as_mut().unwrap().host = None;
            view.set_terminals(vec![(
                sheprd_client::ConnectTarget::Local,
                Terminals::Herdr2,
            )]);
            assert_eq!(
                view.dialog_chat(view.dialog.as_ref().unwrap(), cx),
                Ok(None)
            );
            // Terminal chosen: the agent's own command line, whatever it is.
            view.set_terminals(Vec::new());
            let dialog = view.dialog.as_mut().unwrap();
            dialog.chat = false;
            dialog.kind = Some(AgentKind::Pi);
            assert_eq!(
                view.dialog_chat(view.dialog.as_ref().unwrap(), cx),
                Ok(None)
            );
            assert!(view.offers_agent(view.dialog.as_ref().unwrap(), AgentKind::Pi));
        })
    });
}
