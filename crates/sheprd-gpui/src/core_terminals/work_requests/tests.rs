#![allow(clippy::unwrap_used)]
use super::*;

fn labels(names: &[&str]) -> HashSet<(TerminalId, String)> {
    names
        .iter()
        .map(|name| (TerminalId::new("t1").unwrap(), (*name).into()))
        .collect()
}

#[test]
fn reconnect_and_old_labels_are_never_replayed() {
    let mut seen = Seen::default();
    assert!(seen.take(labels(&["old"])).is_empty());
    assert_eq!(seen.take(labels(&["old", "new"])), labels(&["new"]));
    assert!(seen.take(labels(&["old", "new"])).is_empty());
    assert!(
        seen.take(labels(&[])).is_empty(),
        "cancelled request disappears"
    );
    seen = Seen::default();
    assert!(seen.take(labels(&["new", "during-disconnect"])).is_empty());
}

#[test]
fn exceeding_capacity_cannot_replay_when_labels_disappear() {
    let mut seen = Seen::default();
    seen.take(HashSet::new());
    let names: Vec<_> = (0..=MAX_SEEN).map(|index| index.to_string()).collect();
    let strings: Vec<_> = names.iter().map(String::as_str).collect();
    assert!(seen.take(labels(&strings)).is_empty());
    assert!(seen.take(labels(&["0"])).is_empty());
}

#[test]
fn reopening_a_host_waits_for_a_new_list_and_suppresses_queued_labels() {
    let now = Instant::now();
    let mut seen = Seen::default();
    seen.take(labels(&[]));
    seen.pause(now);
    assert!(!seen.fresh(None));
    assert!(!seen.fresh(Some(now)));
    assert!(seen.fresh(Some(now + std::time::Duration::from_millis(1))));
    assert!(seen.take(labels(&["queued-while-hidden"])).is_empty());
    assert_eq!(
        seen.take(labels(&["queued-while-hidden", "new"])),
        labels(&["new"])
    );
}

fn info(name: &str) -> sheprd_backend::TerminalInfo {
    sheprd_backend::TerminalInfo {
        agent: sheprd_client::protocol::AgentStatus::Unknown,
        cwd: None,
        foreground: None,
        id: TerminalId::new(name).unwrap(),
        labels: Default::default(),
        name: None,
        reporter: None,
        state: sheprd_backend::RunState::Running,
        title: None,
    }
}

/// A chat in a space the window has not shown since it started still reaches
/// it: its saved tab is taken up when it asks, and no other tab is.
#[gpui::test]
fn a_request_from_a_tab_never_shown_takes_up_its_saved_tab(cx: &mut gpui::TestAppContext) {
    use crate::browser::Location;
    use crate::core_terminals::{Hub, panes::Panes};
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let target = sheprd_client::ConnectTarget::Ssh {
                target: "nobody@invalid.invalid".into(),
                session: "work".into(),
            };
            view.endpoints.push(crate::endpoint::Endpoint::new(
                "ssh:work".into(),
                "Work host".into(),
                target.clone(),
                true,
            ));
            view.selected_endpoint = 1;
            view.live.snapshot = None;
            view.config.herdr_2_terminals = true;
            let scope = crate::browser::scope(&view.endpoints[1]);
            view.core_terminals.set_remote_hub_for_test(
                scope.clone(),
                target,
                Hub::with_join(|_| Err(crate::core_terminals::Error::NotBundled)),
            );
            for (name, observe) in [("t1", false), ("t2", false), ("t3", true)] {
                let terminal = TerminalId::new(name).unwrap();
                view.open_kept_workspace(
                    Some(name),
                    std::path::Path::new("/home/me/tools"),
                    Location::core_terminal(Panes::single(terminal), observe),
                    window,
                    cx,
                )
                .unwrap();
            }
            view.core_terminals.tabs.clear();
            // Another window asks this before it refuses for the one named.
            #[cfg(unix)]
            {
                let answers = |view: &SheprdWindow, cx: &App| {
                    ["t1", "t3", "t9"].map(|name| {
                        view.answers_work_terminal(&scope, &TerminalId::new(name).unwrap(), cx)
                    })
                };
                assert_eq!(answers(view, cx), [false; 3], "it reaches no core");
                let dir = tempfile::tempdir().unwrap();
                view.connect_idle_core_for_test(&Host::Remote(scope.clone()), dir.path());
                assert_eq!(answers(view, cx), [true, false, false]);
            }
            let request = format!(
                "{}0123456789abcdef0123456789abcdef",
                sheprd_control_protocol::protocol::work::remote::REQUEST_PREFIX
            );
            let infos = &mut view.core_terminals.remote.get_mut(&scope).unwrap().infos;
            for (name, asks) in [("t1", true), ("t2", false), ("t3", true)] {
                let mut info = info(name);
                if asks {
                    info.labels.insert(request.clone(), "{}".into());
                }
                infos.insert(info);
            }
            view.new_work_requests(cx);
            let driven = ["t1", "t2", "t3"].map(|name| {
                view.core_terminals
                    .drives_work_terminal(&scope, &TerminalId::new(name).unwrap())
            });
            assert_eq!(driven, [true, false, false]);
        });
    });
}
