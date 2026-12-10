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
                shortcuts: super::shortcuts::ShortcutsState::detached(cx),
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
            shortcuts: super::shortcuts::ShortcutsState::detached(cx),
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
                shortcuts: super::shortcuts::ShortcutsState::detached(cx),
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

#[gpui::test]
fn antigravity_is_offered_and_dispatches_as_a_chat(cx: &mut TestAppContext) {
    use super::Chats;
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
            view.repo_mut().snapshot.installed = Some(Arc::new(vec![AgentKind::Antigravity]));
            view.dialog = Some(Dialog {
                item: "pr".into(),
                profile: None,
                kind: Some(AgentKind::Antigravity),
                branch: field.clone(),
                extra: field.clone(),
                shortcuts: super::shortcuts::ShortcutsState::detached(cx),
                model: field,
                picks: Some(Vec::new()),
                offers: Vec::new(),
                mode: None,
                submit_on_picks: false,
                host: None,
                problem: None,
                review: true,
                chat: true,
            });
            view.set_chats(
                Some(Chats {
                    program: "/app/herdr-acp".into(),
                    choice: Default::default(),
                    env: Default::default(),
                    agents: vec![Agent::Antigravity],
                }),
                cx,
            );
            let dialog = view.dialog.as_ref().unwrap();
            assert!(view.offers_agent(dialog, AgentKind::Antigravity));
            assert_eq!(
                view.dialog_chat(dialog, cx).unwrap().unwrap().argv,
                ["/app/herdr-acp", "antigravity"]
            );
        })
    });
}

#[gpui::test]
fn set_repos_updates_stale_workspace_id_for_kept_repositories(cx: &mut TestAppContext) {
    use crate::orchestrator::RepoSpec;
    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().to_string_lossy().into_owned();
    let make_spec = |workspace_id: &str| RepoSpec {
        key: "local\u{1f}/repo/.git".into(),
        host: "Local".into(),
        request: Request {
            target: sheprd_client::ConnectTarget::Local,
            checkout: checkout.clone(),
            workspace_id: workspace_id.into(),
            token: None,
            data_root: Some(dir.path().join("data")),
            azure_store: Default::default(),
            gitlab_store: Default::default(),
            timing: Timing::default(),
        },
    };
    let config = crate::config::Config::default();
    let look = Look {
        theme: crate::config::Theme::default(),
        ui: config.ui,
        mono: config.terminal,
    };
    let (view, cx) = cx.add_window_view(|_, cx| OrchestratorView::new(look, cx));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.set_repos(vec![make_spec("space-89dcbdd8b82f2ad0")], cx);
            assert_eq!(view.workspace_id(), Some("space-89dcbdd8b82f2ad0"));
            view.set_repos(vec![make_spec("w1")], cx);
            assert_eq!(view.workspace_id(), Some("w1"));
        });
    });
}

#[gpui::test]
fn pr_review_dialog_supports_text_shortcuts_chips_picker_and_slash_completion(
    cx: &mut TestAppContext,
) {
    use crate::orchestrator::{Item, ItemKey, Provider, PullRequest, SourceKey};
    use crate::text_shortcuts::Store;
    use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};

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
    let pr = Item {
        key: ItemKey {
            source: SourceKey {
                provider: Provider::Github,
                host: "github.com".into(),
                repository: "sheprd-labs/sheprd".into(),
            },
            native_id: "2029".into(),
        },
        identifier: "#2029".into(),
        title: "Collapse live chat tools".into(),
        state: "open".into(),
        description: None,
        acceptance: None,
        author: Some("yusuf".into()),
        assignee: None,
        url: None,
        labels: Vec::new(),
        priority: None,
        parent_id: None,
        blocked_by: Vec::new(),
        pull_request: Some(PullRequest {
            number: 2029,
            base_ref: "main".into(),
            base_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            head_ref: "fix/toggle-live-tools".into(),
            head_sha: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
            head_repository: Some("yusuf/sheprd".into()),
            additions: Some(10),
            deletions: Some(2),
        }),
        activity: None,
        created_at: None,
        updated_at: None,
    };
    let key = pr.key.canonical();
    cx.update(|cx| {
        Store::hold(
            cx,
            TextShortcuts::new(
                vec![
                    TextShortcut {
                        id: "S1".into(),
                        title: "Security review".into(),
                        text: "Focus on security regressions and input bounds.".into(),
                        uses: 0,
                        pinned: true,
                    },
                    TextShortcut {
                        id: "S2".into(),
                        title: "Check tests".into(),
                        text: "Verify unit tests cover every edge case.".into(),
                        uses: 0,
                        pinned: false,
                    },
                ],
                1,
            ),
        );
    });
    let (view, cx) = cx.add_window_view(|_, cx| OrchestratorView::with_repo(request, look, cx));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.repo_mut().snapshot.items = Arc::new(vec![pr]);
            view.refresh_rows();
            view.open_review(key, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("orchestrator-shortcuts-chips").is_some());
    assert!(cx.debug_bounds("orchestrator-shortcuts-toggle").is_some());

    // Slash completion: typing `/test` then Enter replaces `/test` with the
    // matching shortcut and keeps the dialog open.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let extra = view.dialog.as_ref().unwrap().extra.clone();
            extra.update(cx, |input, cx| input.set_text_at("/test", 5, cx));
            assert!(view.dialog_key("enter", window, cx));
            assert!(view.dialog.is_some(), "picking a shortcut must not submit");
            assert_eq!(
                extra.read(cx).text(),
                "Verify unit tests cover every edge case."
            );
        });
    });

    // Picker: toggle open, filter to "security", Enter appends with a space,
    // records use, and keeps the dialog open.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.toggle_dialog_shortcuts(window, cx);
            assert!(view.dialog.as_ref().unwrap().shortcuts.open);
            let search = view.dialog.as_ref().unwrap().shortcuts.search.clone();
            search.update(cx, |input, cx| input.set_text_at("security", 8, cx));
            assert!(view.dialog_key("enter", window, cx));
            assert!(view.dialog.is_some());
            assert!(!view.dialog.as_ref().unwrap().shortcuts.open);
            let extra = view.dialog.as_ref().unwrap().extra.read(cx).text();
            assert_eq!(
                extra,
                "Verify unit tests cover every edge case. Focus on security regressions and input bounds."
            );
        });
        let shortcuts = Store::current(cx);
        assert_eq!(
            shortcuts.shortcuts.iter().find(|s| s.id == "S1").unwrap().uses,
            1
        );
        assert_eq!(
            shortcuts.shortcuts.iter().find(|s| s.id == "S2").unwrap().uses,
            1
        );
    });

    // Escape closes an open shortcuts picker without closing the dialog.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.toggle_dialog_shortcuts(window, cx);
            assert!(view.dialog.as_ref().unwrap().shortcuts.open);
            assert!(view.dialog_key("escape", window, cx));
            assert!(view.dialog.is_some());
            assert!(!view.dialog.as_ref().unwrap().shortcuts.open);
        });
    });
}

#[gpui::test]
fn immediate_retry_avoids_branch_attempted_before_sync(cx: &mut TestAppContext) {
    use crate::orchestrator::{Item, ItemKey, Provider, PullRequest, SourceKey};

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
    let pr = Item {
        key: ItemKey {
            source: SourceKey {
                provider: Provider::Github,
                host: "github.com".into(),
                repository: "sheprd-labs/sheprd".into(),
            },
            native_id: "2029".into(),
        },
        identifier: "#2029".into(),
        title: "Collapse live chat tools".into(),
        state: "open".into(),
        description: None,
        acceptance: None,
        author: Some("yusuf".into()),
        assignee: None,
        url: None,
        labels: Vec::new(),
        priority: None,
        parent_id: None,
        blocked_by: Vec::new(),
        pull_request: Some(PullRequest {
            number: 2029,
            base_ref: "main".into(),
            base_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            head_ref: "fix/toggle-live-tools".into(),
            head_sha: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
            head_repository: Some("yusuf/sheprd".into()),
            additions: Some(10),
            deletions: Some(2),
        }),
        activity: None,
        created_at: None,
        updated_at: None,
    };
    let key = pr.key.canonical();
    let (view, cx) = cx.add_window_view(|_, cx| OrchestratorView::with_repo(request, look, cx));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.repo_mut().snapshot.items = Arc::new(vec![pr]);
            view.repo_mut().snapshot.installed = Some(Arc::new(vec![AgentKind::Claude]));
            view.refresh_rows();

            view.open_review(key.clone(), window, cx);
            let first = view
                .dialog
                .as_ref()
                .unwrap()
                .branch
                .read(cx)
                .text()
                .to_owned();
            // Simulate submitting that branch and failing with cleanup that
            // clears run.workspace while snapshot.branches has not synced yet.
            view.repo_mut().record_attempted_branch(first.clone());
            view.close_overlays(window, cx);

            view.open_review(key, window, cx);
            let retry = view
                .dialog
                .as_ref()
                .unwrap()
                .branch
                .read(cx)
                .text()
                .to_owned();
            assert_ne!(retry, first, "retry must not reuse the attempted branch");
            assert!(
                retry.contains("-2-"),
                "retry should number before the hash suffix, got {retry}"
            );
        });
    });
}

#[gpui::test]
fn starting_indicator_survives_other_action_notices(cx: &mut TestAppContext) {
    use crate::orchestrator::{Notice, actions::Done};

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

    // Mark a dispatch in flight and deliver an unrelated non-dispatch notice.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.repo_mut().pending_dispatches = 1;
            view.notice = Some(Notice {
                outcome: Ok(Done::Sent),
                dispatch: false,
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.dispatching()),
        "non-dispatch notice must not clear pending dispatch"
    );
    assert!(
        cx.debug_bounds("orchestrator-notice-dispatching").is_some(),
        "starting banner must stay visible while dispatch is still pending"
    );

    // An unrelated host report (e.g., workspace closed on Open) must not clear
    // the pending dispatch either.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.report(crate::orchestrator::Error::WorkspaceClosed, cx);
        });
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.dispatching()));
    assert!(cx.debug_bounds("orchestrator-notice-dispatching").is_some());

    // Only settling the repo's own dispatch clears the starting indicator.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let repo_key = view.repo_mut().key.clone();
            view.report_dispatch_error(&repo_key, crate::orchestrator::Error::HostCannotTake, cx);
        });
    });
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, _| view.dispatching()));
    assert!(cx.debug_bounds("orchestrator-notice-dispatching").is_none());

    // Two dispatches finishing in the same drained notice batch both settle
    // pending_dispatches, even when followed by a non-dispatch notice.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.repo_mut().pending_dispatches = 2;
            let latest = view.repo_mut().take_notices(vec![
                Notice {
                    outcome: Ok(Done::Started),
                    dispatch: true,
                },
                Notice {
                    outcome: Ok(Done::Started),
                    dispatch: true,
                },
                Notice {
                    outcome: Ok(Done::Sent),
                    dispatch: false,
                },
            ]);
            view.notice = latest;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(
        !view.read_with(cx, |view, _| view.dispatching()),
        "both dispatch notices in one batch must decrement pending_dispatches"
    );
    assert!(cx.debug_bounds("orchestrator-notice-dispatching").is_none());
}

#[gpui::test]
fn shortcuts_picker_scrolls_selected_row_into_view(cx: &mut TestAppContext) {
    use crate::orchestrator::{Item, ItemKey, Provider, PullRequest, SourceKey};
    use crate::text_shortcuts::Store;
    use gpui::px;
    use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};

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
    let pr = Item {
        key: ItemKey {
            source: SourceKey {
                provider: Provider::Github,
                host: "github.com".into(),
                repository: "sheprd-labs/sheprd".into(),
            },
            native_id: "2029".into(),
        },
        identifier: "#2029".into(),
        title: "Collapse live chat tools".into(),
        state: "open".into(),
        description: None,
        acceptance: None,
        author: Some("yusuf".into()),
        assignee: None,
        url: None,
        labels: Vec::new(),
        priority: None,
        parent_id: None,
        blocked_by: Vec::new(),
        pull_request: Some(PullRequest {
            number: 2029,
            base_ref: "main".into(),
            base_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            head_ref: "fix/toggle-live-tools".into(),
            head_sha: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
            head_repository: Some("yusuf/sheprd".into()),
            additions: Some(10),
            deletions: Some(2),
        }),
        activity: None,
        created_at: None,
        updated_at: None,
    };
    let key = pr.key.canonical();
    let many: Vec<TextShortcut> = (0..12)
        .map(|i| TextShortcut {
            id: format!("S{i}"),
            title: format!("Shortcut {i}"),
            text: format!("Run checklist item {i} thoroughly."),
            uses: 0,
            pinned: false,
        })
        .collect();
    cx.update(|cx| Store::hold(cx, TextShortcuts::new(many, 1)));
    let (view, cx) = cx.add_window_view(|_, cx| OrchestratorView::with_repo(request, look, cx));
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    };
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.repo_mut().snapshot.items = Arc::new(vec![pr]);
            view.refresh_rows();
            view.open_review(key, window, cx);
            view.toggle_dialog_shortcuts(window, cx);
        });
    });
    draw(cx);
    let list = cx.debug_bounds("orchestrator-shortcuts-rows").unwrap();
    let last = cx.debug_bounds("orchestrator-picker-shortcut-11").unwrap();
    assert!(
        last.bottom() > list.bottom(),
        "fixture must overflow the 200px picker viewport: last={last:?} list={list:?}"
    );

    // Pressing Up from index 0 wraps to the last shortcut and scrolls it into view.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.dialog_key("up", window, cx));
            assert_eq!(view.dialog.as_ref().unwrap().shortcuts.selected, 11);
        });
    });
    draw(cx);
    let list = cx.debug_bounds("orchestrator-shortcuts-rows").unwrap();
    let last = cx.debug_bounds("orchestrator-picker-shortcut-11").unwrap();
    assert!(
        last.top() >= list.top() - px(1.) && last.bottom() <= list.bottom() + px(1.),
        "selected row must scroll into picker viewport: last={last:?} list={list:?}"
    );
}
