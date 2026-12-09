use super::*;

#[test]
fn the_script_asks_the_daemon_without_installing_it() {
    assert!(SCRIPT.contains("\"$program\" pull-requests"));
    assert!(SCRIPT.contains("if [ -x \"$program\" ]"));
}

#[test]
fn a_host_without_a_daemon_says_nothing_and_a_bad_answer_is_refused() {
    assert!(parse(b"").unwrap().is_none());
    assert!(parse(b" \n").unwrap().is_none());
    assert!(matches!(parse(b"{"), Err(Error::Answer(_))));
    // A report must name its boot.
    assert!(matches!(
        parse(br#"{"boot_id":"","entries":[]}"#),
        Err(Error::Invalid)
    ));
    let shown = parse(
        br#"{"boot_id":"boot-1","entries":[{"workspace_id":"w1","cwd":"/src/api","branch":"fix","number":7,"url":"https://github.com/acme/api/pull/7","tone":"ready","title":"Fix it","state":"OPEN"}]}"#,
    )
    .unwrap()
    .unwrap();
    assert_eq!(shown.entries[0].number, 7);
    assert_eq!(shown.entries[0].title, "Fix it");
    // An older daemon's entry has no title or state.
    let older = parse(
        br#"{"boot_id":"boot-1","entries":[{"workspace_id":"w1","cwd":"/src/api","branch":"fix","number":7,"url":"https://github.com/acme/api/pull/7","tone":"merged"}]}"#,
    )
    .unwrap()
    .unwrap();
    assert!(older.entries[0].title.is_empty());
}

mod window {
    use super::*;
    use crate::pull_request::{Input, Origin, Tone, View};
    use gpui::TestAppContext;
    use sheprd_remote_control::control::pull_requests::WorkspacePullRequest;

    const STUDIO: &str = "ssh:studio";

    fn report(boot: &str) -> PullRequests {
        PullRequests {
            boot_id: boot.into(),
            entries: vec![WorkspacePullRequest {
                workspace_id: "w4".into(),
                cwd: "/tmp".into(),
                branch: "worktree/sidebar-child".into(),
                number: 42,
                url: "https://github.com/acme/agent-launcher/pull/42".into(),
                tone: Tone::Ready,
                title: "Child".into(),
                state: crate::pull_request::State::Open,
            }],
            ..PullRequests::default()
        }
    }

    fn input(branch: &str) -> Input {
        Input {
            checkout: None,
            repo_key: Some("/fixture/agent-launcher/.git".into()),
            branch: branch.into(),
        }
    }

    fn reported() -> View {
        View {
            origin: Origin::Ssh("me@studio".into()),
            login: apply::HOST_LOGIN.into(),
        }
    }

    #[gpui::test]
    fn a_hosts_report_shows_its_pull_requests_without_a_local_account(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                let mut endpoint = crate::endpoint::Endpoint::new(
                    STUDIO.into(),
                    "studio".into(),
                    ConnectTarget::Ssh {
                        target: "me@studio".into(),
                        session: "default".into(),
                    },
                    true,
                );
                endpoint.never_connect();
                endpoint.live.snapshot =
                    Some(Arc::new(crate::sidebar::layout_tests::ssh_snapshot(8)));
                view.endpoints.push(endpoint);
                // No GitHub account here at all.
                assert!(view.endpoint_pr_view(1).is_none());

                HostPullRequests::seed(cx, STUDIO, report("layout-test"));
                assert!(view.apply_reported_pull_requests(cx));
                assert!(!view.apply_reported_pull_requests(cx), "unchanged");
                assert_eq!(view.endpoint_pr_view(1), Some(reported()));
                let cache = &view.menu.pr_cache;
                let found = cache.peek_input(&reported(), &input("worktree/sidebar-child"));
                let found = found.unwrap();
                assert_eq!(found.number, 42);
                assert_eq!(found.title, "Child");
                assert_eq!(found.tone(), Tone::Ready);
                drop(found);
                // A checkout the report has no pull request for has none.
                let other = input("worktree/sidebar-child-with-a-long-readable-branch-name");
                assert!(cache.peek_input(&reported(), &other).is_none());

                // Selected, its menus read the report and nothing is asked.
                view.selected_endpoint = 1;
                view.live.snapshot = view.endpoints[1].live.snapshot.clone();
                view.sync_pr_scope();
                assert_eq!(
                    view.menu
                        .pr_cache
                        .get(&input("worktree/sidebar-child"))
                        .map(|pr| pr.number),
                    Some(42)
                );
                assert!(view.pr_tokens().is_none());

                // A report from another boot of the host's Herdr names other
                // workspaces: it is not shown.
                HostPullRequests::seed(cx, STUDIO, report("another-boot"));
                assert!(view.apply_reported_pull_requests(cx));
                assert!(view.reported_pr_view(1).is_none());
                assert!(
                    view.menu
                        .pr_cache
                        .peek_input(&reported(), &input("worktree/sidebar-child"))
                        .is_none()
                );
            });
        });
    }
}
