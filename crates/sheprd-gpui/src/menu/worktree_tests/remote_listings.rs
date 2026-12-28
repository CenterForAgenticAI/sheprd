use super::*;
use crate::pull_request::Origin as Host;

fn select_remote(view: &mut SheprdWindow) {
    view.endpoints.push(crate::endpoint::Endpoint::new(
        "ssh:work".into(),
        "Work".into(),
        sheprd_client::ConnectTarget::Ssh {
            target: "me@work".into(),
            session: "default".into(),
        },
        true,
    ));
    view.selected_endpoint = 1;
    view.live.local_daemon_peer = false;
}

#[gpui::test]
fn remote_picker_uses_the_hosts_account_and_repository(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|_, cx| view.update(cx, |view, _| select_remote(view)));
    open_dialog(&view, cx, true, Tab::New);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.local_daemon_peer = false;
            let main = view.repo_items_request().unwrap();
            assert_eq!(main.0.host, Host::Ssh("me@work".into()));
            assert_eq!(
                main.0.input.repo_key.as_deref(),
                Some("/fixture/agent-launcher/.git")
            );
            assert_eq!(
                main.1.github.as_ref().unwrap().key(),
                view.main_tokens().unwrap().key()
            );

            let mut auth = crate::github::Auth::connected_fixture();
            auth.profile.as_mut().unwrap().login = "work-user".into();
            view.menu.github_hosts.insert("ssh:work".into(), auth);
            view.menu.github = Default::default();
            let (_, tokens) = view.repo_items_request().unwrap();
            assert_eq!(
                tokens.github.as_ref().unwrap().key(),
                view.pr_tokens().unwrap().key()
            );
            assert_ne!(
                tokens.github.as_ref().unwrap().key(),
                main.1.github.as_ref().unwrap().key()
            );

            // A device-only sign-in enables both tabs even with Local signed out.
            for kind in [Kind::Issue, Kind::PullRequest] {
                view.select_worktree_tab(Tab::Items(kind), window, cx);
                let source = view.menu.worktree.as_ref().unwrap();
                assert_eq!(source.tab, Tab::Items(kind));
                assert!(source.lookup.message.is_none());
                assert!(source.item(0).is_some());
            }
            view.pick_worktree_row(1, cx);
            let source = view.menu.worktree.as_ref().unwrap();
            assert!(source.lookup.loading);
            assert!(matches!(&source.pending, Some(Pending::Item(item)) if item.number == 51));
            assert!(view.menu.error.is_none());
        });
    });
}

#[gpui::test]
fn remote_picker_rejects_stale_disconnected_and_unknown_endpoints(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|_, cx| view.update(cx, |view, _| select_remote(view)));
    open_dialog(&view, cx, true, Tab::New);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.live.local_daemon_peer = false;
            view.endpoints[1].generation += 1;
            assert!(matches!(
                view.repo_items_request(),
                Err(crate::Error::StaleWorkspace)
            ));
            view.endpoints[1].generation -= 1;
            view.live.status = crate::state::ConnectionStatus::Disconnected;
            assert!(view.repo_items_request().is_err());
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.endpoints[1].connection.target =
                sheprd_client::ConnectTarget::Socket("/forwarded.sock".into());
            assert!(matches!(
                view.repo_items_request(),
                Err(crate::Error::GitHub(sheprd_github::Error::PullRequest(
                    sheprd_github::pull_request::Error::UntrustedEndpoint
                )))
            ));
        });
    });
}

/// Herdr attaches worktree metadata only once a worktree was made through it,
/// so a device's space merely opened in a repository has none. Its pull
/// request and its listings are looked up from its directory on that device.
#[gpui::test]
fn a_remote_space_without_metadata_is_looked_up_from_its_directory(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    let expected = crate::pull_request::Input {
        checkout: Some("/home/me/code/project".into()),
        repo_key: None,
        branch: "main".into(),
    };
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            select_remote(view);
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.menu.github = crate::github::Auth::connected_fixture();
            let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            let workspace = &mut snapshot.workspaces[0];
            workspace.worktree = None;
            workspace.branch = Some("main".into());
            workspace.new_workspace_cwd = "/home/me/code/project".into();
            let id = workspace.workspace_id.clone();
            let host = Host::Ssh("me@work".into());
            // The background scan asks for the very key the menu reads.
            assert_eq!(
                crate::menu::pr::workspace_pr_inputs(snapshot, &host, Some(&id), 0).next(),
                Some(expected.clone())
            );
            view.open_workspace_menu(&id, Default::default(), window, cx);
            assert_eq!(view.menu.pr.message, None);
            assert!(view.menu.pr.loading);
            view.seed_pr(
                expected.clone(),
                crate::pull_request::fixture().unwrap(),
                std::time::Instant::now(),
            );
            view.refresh_workspace_pr();
            assert_eq!(view.menu.pr.value.as_ref().unwrap().number, 8);

            let (target, _) = view.repo_items_request().unwrap();
            assert_eq!(target.host, host);
            assert_eq!(target.input, expected);
        });
    });
}

/// A listing that failed says why where its rows would be, not that the
/// repository has no open pull requests.
#[gpui::test]
fn a_failed_listing_never_reads_as_an_empty_one(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    open_dialog(&view, cx, true, Tab::Items(Kind::PullRequest));
    assert!(cx.debug_bounds("worktree-count").is_some());
    for kind in [Kind::PullRequest, Kind::Issue] {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                let source = view.menu.worktree.as_mut().unwrap();
                source.tab = Tab::Items(kind);
                source.lookup.items.clear();
                source.lookup.message = Some("The host could not be reached.".into());
                source.refresh();
                cx.notify();
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("worktree-failed").is_some());
        assert!(cx.debug_bounds("worktree-count").is_none());
        assert!(cx.debug_bounds("worktree-empty").is_none());
    }
}
