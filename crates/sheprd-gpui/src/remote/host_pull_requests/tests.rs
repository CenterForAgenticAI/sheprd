use super::*;
use sheprd_remote_control::control::pull_requests::AbsentPullRequest;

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

#[test]
fn a_window_with_fewer_devices_keeps_anothers_asks() {
    let (one, two) = (EntityId::from(1_u64), EntityId::from(2_u64));
    let studio = ConnectTarget::Ssh {
        target: "me@studio".into(),
        session: "default".into(),
    };
    let now = Instant::now();
    let mut hosts = HostPullRequests::default();
    hosts.reach_at(
        one,
        BTreeMap::from([("ssh:studio".into(), studio.clone())]),
        now,
    );
    hosts.links.insert(
        "ssh:studio".into(),
        Link {
            last: Some(now),
            running: false,
            quiet: false,
        },
    );
    // Another window, still connecting, reaches nothing yet: the device's
    // last ask stands, so it is not asked again at once.
    hosts.reach_at(two, BTreeMap::new(), now);
    assert!(hosts.links.contains_key("ssh:studio"));
    assert!(hosts.reached().contains_key("ssh:studio"));
    // Once no window has said it reaches the device for a while, it is
    // forgotten.
    let later = now + WINDOW_SILENCE + Duration::from_secs(1);
    hosts.reach_at(two, BTreeMap::new(), later);
    assert!(!hosts.links.contains_key("ssh:studio"));
}

#[test]
fn only_changed_reports_wake_subscribers_and_equal_answers_renew_freshness() {
    let mut hosts = HostPullRequests::default();
    let window = EntityId::from(1_u64);
    let now = Instant::now();
    let reach = BTreeMap::from([(
        "host".into(),
        ConnectTarget::Ssh {
            target: "host".into(),
            session: "default".into(),
        },
    )]);
    hosts.reach_at(window, reach.clone(), now);
    hosts.reach_at(EntityId::from(2_u64), BTreeMap::new(), now);
    let report = PullRequests {
        boot_id: "one".into(),
        absent: vec![AbsentPullRequest {
            workspace_id: "w1".into(),
            cwd: "/src/api".into(),
            branch: "fix".into(),
        }],
        ..Default::default()
    };
    assert_eq!(
        hosts.accept("host", Ok(Some(report.clone())), now),
        [window]
    );
    let later = now + Duration::from_secs(1);
    assert!(
        hosts
            .accept("host", Ok(Some(report.clone())), later)
            .is_empty()
    );
    assert_eq!(hosts.reports["host"].at, later);
    assert!(
        hosts
            .accept("host", Err(Error::Unsupported), later)
            .is_empty()
    );
    let stale = later + FRESH;
    hosts.reach_at(window, reach, stale);
    assert_eq!(hosts.accept("host", Ok(Some(report)), stale), [window]);
    assert_eq!(hosts.accept("host", Ok(None), stale), [window]);
    assert!(hosts.accept("host", Ok(None), stale).is_empty());
}

#[test]
fn a_report_nothing_keeps_current_leaves_this_computers_lookups() {
    let mut hosts = HostPullRequests::default();
    let now = Instant::now();
    let answered = PullRequests {
        boot_id: "one".into(),
        absent: vec![AbsentPullRequest {
            workspace_id: "w1".into(),
            cwd: "/src/api".into(),
            branch: "fix".into(),
        }],
        ..Default::default()
    };
    // An older daemon whose Sheprd closed before its first lookup.
    let empty = PullRequests {
        boot_id: "one".into(),
        ..Default::default()
    };
    hosts.accept("host", Ok(Some(empty)), now);
    assert!(!hosts.reports.contains_key("host"));
    // The host still answers, so it is asked again as soon as any other.
    assert!(!hosts.links["host"].quiet);
    hosts.accept("host", Ok(Some(answered.clone())), now);
    assert!(hosts.reports.contains_key("host"));
    // Sheprd closed there, and its daemon reads none itself: the report
    // shown until now goes.
    let stale = PullRequests {
        live: Some(false),
        ..answered
    };
    hosts.accept("host", Ok(Some(stale)), now);
    assert!(!hosts.reports.contains_key("host"));
}

mod window {
    use super::*;
    use crate::pull_request::{Input, Origin, Tone, View};
    use crate::sidebar::layout_tests::{CHILD_CWD, LONG_BRANCH_CWD};
    use gpui::TestAppContext;
    use sheprd_remote_control::control::pull_requests::{Details, WorkspacePullRequest};

    const STUDIO: &str = "ssh:studio";
    const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

    fn report(boot: &str) -> PullRequests {
        PullRequests {
            boot_id: boot.into(),
            entries: vec![WorkspacePullRequest {
                workspace_id: "w4".into(),
                cwd: CHILD_CWD.into(),
                branch: "worktree/sidebar-child".into(),
                number: 42,
                url: "https://github.com/acme/agent-launcher/pull/42".into(),
                tone: Tone::Ready,
                title: "Child".into(),
                state: crate::pull_request::State::Open,
                details: Some(Details {
                    base: "main".into(),
                    additions: 12,
                    deletions: 3,
                    changed_files: 2,
                }),
                facts: None,
                head_oid: HEAD.into(),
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
                // Its base and size show, and merged cleanup can check its
                // head against the checkout's.
                assert!(found.has_details());
                assert_eq!(found.base_ref_name, "main");
                assert_eq!(
                    (found.additions, found.deletions, found.changed_files),
                    (12, 3, 2)
                );
                assert_eq!(found.head_ref_oid, HEAD);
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

    fn studio(view: &mut crate::SheprdWindow) {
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
        endpoint.live.snapshot = Some(Arc::new(crate::sidebar::layout_tests::ssh_snapshot(8)));
        view.endpoints.push(endpoint);
    }

    #[gpui::test]
    fn a_pencil_alone_keeps_this_computers_pr_lookups(cx: &mut TestAppContext) {
        use sheprd_remote_control::control::pull_requests::UncommittedCheckout;
        let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                studio(view);
                let mut shown = report("layout-test");
                let entry = shown.entries.remove(0);
                shown.uncommitted.push(UncommittedCheckout {
                    workspace_id: entry.workspace_id,
                    cwd: entry.cwd,
                    branch: entry.branch,
                });
                let mut hosts = HostPullRequests::default();
                hosts.accept(STUDIO, Ok(Some(shown)), Instant::now());
                cx.set_global(hosts);
                assert!(!view.apply_reported_pull_requests(cx));
                assert!(view.reported_pr_view(1).is_none());
                let sessions = view.sessions(1);
                let session = sessions.merged();
                let child = session.workspace("w4").unwrap();
                assert_eq!(
                    view.uncommitted_source(1, cx).unwrap().of(child),
                    Some(true)
                );
            })
        });
    }

    fn entry(workspace: &str, cwd: &str, branch: &str, url: &str) -> WorkspacePullRequest {
        WorkspacePullRequest {
            workspace_id: workspace.into(),
            cwd: cwd.into(),
            branch: branch.into(),
            number: 9,
            url: url.into(),
            tone: Tone::Ready,
            title: String::new(),
            state: crate::pull_request::State::Open,
            details: None,
            facts: None,
            head_oid: String::new(),
        }
    }

    #[gpui::test]
    fn only_what_a_host_answers_is_recorded_and_its_links_stay_on_forges(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                studio(view);
                let long = "worktree/sidebar-child-with-a-long-readable-branch-name";
                let mut shown = report("layout-test");
                // A link a compromised host could point anywhere.
                shown.entries.push(entry(
                    "w3",
                    "/fixture/agent-launcher",
                    "develop",
                    "https://github.com.login-verify.example/pull/9",
                ));
                shown.absent.push(AbsentPullRequest {
                    workspace_id: "w5".into(),
                    cwd: LONG_BRANCH_CWD.into(),
                    branch: long.into(),
                });
                HostPullRequests::seed(cx, STUDIO, shown.clone());
                assert!(view.apply_reported_pull_requests(cx));
                let cache = &view.menu.pr_cache;
                assert_eq!(
                    cache
                        .peek_input(&reported(), &input("worktree/sidebar-child"))
                        .map(|pr| pr.number),
                    Some(42)
                );
                // Said to have none: none.
                assert!(cache.found_none(&reported(), &input(long)));
                // Facts of a checkout the host leaves out come from this
                // computer's own lookup; of one it answers, only from it.
                assert_eq!(view.reported_pr_facts(1, &input("develop")), None);
                assert_eq!(view.reported_pr_facts(1, &input(long)), Some(None));
                // Its link is off the forges: unanswered, not "none".
                assert!(!cache.holds(&reported(), [input("develop")].iter()));
                assert!(!cache.found_none(&reported(), &input("develop")));

                // A report that has not reached a checkout yet does not call
                // it empty.
                shown.absent.clear();
                HostPullRequests::seed(cx, STUDIO, shown.clone());
                assert!(view.apply_reported_pull_requests(cx));
                assert!(!view.menu.pr_cache.holds(&reported(), [input(long)].iter()));

                // Answers the shared store evicted for other devices come
                // back with the next unchanged report, and only then, so
                // devices crowding the store do not refill it every frame.
                view.menu
                    .pr_cache
                    .report(&reported(), Vec::new(), Instant::now());
                assert!(!view.apply_reported_pull_requests(cx), "same report");
                HostPullRequests::seed(cx, STUDIO, shown.clone());
                assert!(view.apply_reported_pull_requests(cx));
                assert_eq!(
                    view.menu
                        .pr_cache
                        .peek_input(&reported(), &input("worktree/sidebar-child"))
                        .map(|pr| pr.number),
                    Some(42)
                );
                assert!(!view.apply_reported_pull_requests(cx), "unchanged");
            });
        });
    }

    #[gpui::test]
    fn a_reporting_host_keeps_its_badges_with_no_account_here(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                studio(view);
                view.selected_endpoint = 1;
                view.live.snapshot = view.endpoints[1].live.snapshot.clone();
                HostPullRequests::seed(cx, STUDIO, report("layout-test"));
                assert!(view.apply_reported_pull_requests(cx));
                assert!(!view.pr_signed_in());
                // The signed-out cleanup leaves a reporting host's answers.
                view.update_workspace_pr_with_closed(&[]);
                assert_eq!(
                    view.menu
                        .pr_cache
                        .peek_input(&reported(), &input("worktree/sidebar-child"))
                        .map(|pr| pr.number),
                    Some(42)
                );
            });
        });
    }

    #[gpui::test]
    fn reported_links_open_only_on_known_forges(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert!(view.known_forge("https://github.com/acme/api/pull/7"));
            assert!(view.known_forge("https://octocorp.ghe.com/acme/api/pull/7"));
            assert!(!view.known_forge("https://github.com.login-verify.example/pull/7"));
            assert!(!view.known_forge("https://evil.example/acme/api/pull/7"));
            assert!(!view.known_forge("https://a.b.ghe.com/acme/api/pull/7"));
            // An Enterprise Server no account here signs in to.
            assert!(!view.known_forge("https://git.example.com/acme/api/pull/7"));
        });
    }
}
