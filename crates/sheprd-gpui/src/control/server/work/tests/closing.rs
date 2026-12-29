use super::*;
use crate::{
    browser::{Location, Store},
    control::protocol::work::{Reply, SpaceCloseOutcome},
    core_terminals::panes::Panes,
};
use sheprd_backend::{AgentStatus, RunState, TerminalId, TerminalInfo};

fn kept(
    view: &mut SheprdWindow,
    folder: &str,
    terminal: &str,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<SheprdWindow>,
) -> String {
    let terminal = TerminalId::new(terminal).unwrap();
    let location = Location::core_terminal(Panes::single(terminal.clone()), false);
    let id = view
        .open_kept_workspace(None, std::path::Path::new(folder), location, window, cx)
        .unwrap();
    let tab = view.core_terminals.tab_of(&terminal).unwrap();
    let scope = crate::browser::scope(&view.endpoints[0]);
    view.core_terminals.place_for_test(tab, scope, &id);
    id
}

fn working(name: &str) -> TerminalInfo {
    TerminalInfo {
        agent: AgentStatus::Working,
        cwd: None,
        foreground: None,
        id: TerminalId::new(name).unwrap(),
        labels: Default::default(),
        name: None,
        reporter: Some("claude".into()),
        state: RunState::Running,
        title: None,
    }
}

fn outcomes(response: Response) -> Vec<(String, SpaceCloseOutcome, Vec<String>)> {
    let Response::Work {
        reply: Reply::SpacesClosed { spaces, .. },
    } = response
    else {
        panic!("space close answer: {response:?}")
    };
    spaces
        .into_iter()
        .map(|space| (space.workspace, space.outcome, space.busy))
        .collect()
}

#[gpui::test]
fn space_close_closes_other_kept_spaces_but_never_the_callers_or_a_busy_one(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            let (own, idle, busy) = if cfg!(windows) {
                ("C:/src/own", "C:/src/idle", "C:/src/busy")
            } else {
                ("/src/own", "/src/idle", "/src/busy")
            };
            let own = kept(view, own, "t1", window, cx);
            let idle = kept(view, idle, "t2", window, cx);
            // A tmux terminal, whose report needs no connected core.
            let busy = kept(
                view,
                busy,
                "tmux-01234567-89ab-cdef-0123-456789abcdef",
                window,
                cx,
            );
            view.core_terminals
                .set_tmux_available_for_test(&crate::core_terminals::Host::Local, true);
            view.core_terminals
                .list_local_for_test(vec![working("tmux-01234567-89ab-cdef-0123-456789abcdef")]);
            let scope = crate::browser::scope(&view.endpoints[0]);
            let caller = Caller {
                terminal_id: Some("t1".into()),
                ..caller(None)
            };
            let ids = [idle.clone(), own.clone(), busy.clone(), "nope".to_owned()];

            // A dry run says what would happen and closes nothing.
            let dry = outcomes(close::close_in(
                view, &caller, &ids, false, true, window, cx,
            ));
            assert_eq!(
                dry,
                vec![
                    (idle.clone(), SpaceCloseOutcome::WouldClose, vec![]),
                    (own.clone(), SpaceCloseOutcome::Caller, vec![]),
                    (
                        busy.clone(),
                        SpaceCloseOutcome::Busy,
                        vec!["tmux-01234567-89ab-cdef-0123-456789abcdef".to_owned()]
                    ),
                    ("nope".to_owned(), SpaceCloseOutcome::NotFound, vec![]),
                ]
            );
            assert!(cx.global::<Store>().kept_workspace(&scope, &idle).is_some());

            let done = outcomes(close::close_in(
                view, &caller, &ids, false, false, window, cx,
            ));
            assert_eq!(done[0].1, SpaceCloseOutcome::Closed);
            assert_eq!(done[1].1, SpaceCloseOutcome::Caller);
            assert_eq!(done[2].1, SpaceCloseOutcome::Busy);
            let store = cx.global::<Store>();
            assert!(store.kept_workspace(&scope, &idle).is_none());
            assert!(store.kept_workspace(&scope, &own).is_some());
            assert!(store.kept_workspace(&scope, &busy).is_some());

            // --force closes the busy one; the caller's stays whatever.
            let ids = [busy.clone(), own.clone()];
            let forced = close::close_in(view, &caller, &ids, true, false, window, cx);
            // The caller's chat is told what its agent closed.
            let Response::Work {
                reply: Reply::SpacesClosed { spaces, .. },
            } = &forced
            else {
                panic!("the spaces");
            };
            assert_eq!(
                spaces[0].panes,
                ["tmux-01234567-89ab-cdef-0123-456789abcdef"]
            );
            assert!(spaces[0].path.as_deref().unwrap().ends_with("/src/busy"));
            assert_eq!((&spaces[1].path, spaces[1].panes.len()), (&None, 0));
            let forced = outcomes(forced);
            assert_eq!(forced[0].1, SpaceCloseOutcome::Closed);
            assert_eq!(forced[1].1, SpaceCloseOutcome::Caller);
            let store = cx.global::<Store>();
            assert!(store.kept_workspace(&scope, &busy).is_none());
            assert!(store.kept_workspace(&scope, &own).is_some());
        })
    });
}

#[gpui::test]
fn space_list_names_every_kept_space_git_or_not_and_marks_the_callers(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            let (own, other) = if cfg!(windows) {
                ("C:/notes/own", "C:/notes/other")
            } else {
                ("/notes/own", "/notes/other")
            };
            let own_id = kept(view, own, "t1", window, cx);
            let other_id = kept(view, other, "t2", window, cx);
            let caller = Caller {
                terminal_id: Some("t1".into()),
                ..caller(None)
            };
            let Response::Work {
                reply: Reply::KeptSpaces { spaces, omitted },
            } = close::list(view, &caller, cx)
            else {
                panic!("space list answer")
            };
            let listed: Vec<_> = spaces
                .iter()
                .map(|space| (space.workspace.as_str(), space.path.as_str(), space.own))
                .collect();
            assert_eq!(omitted, 0);
            assert!(listed.contains(&(own_id.as_str(), own, true)), "{listed:?}");
            assert!(
                listed.contains(&(other_id.as_str(), other, false)),
                "{listed:?}"
            );
        })
    });
}

#[test]
fn a_space_list_of_long_folders_still_fits_one_message() {
    use super::closed::{REPLY_BUDGET, fitting};
    use crate::control::protocol::{MAX_MESSAGE, work::KeptSpaceInfo};
    let rows = (0..64).map(|n| KeptSpaceInfo {
        workspace: format!("space-{n}"),
        label: "l".repeat(256),
        path: format!("/{}", "p".repeat(4095)),
        own: false,
    });
    let (spaces, omitted) = fitting(rows, REPLY_BUDGET);
    assert!(!spaces.is_empty());
    assert!(omitted > 0);
    assert_eq!(spaces.len() + omitted, 64);
    let reply = Response::Work {
        reply: Reply::KeptSpaces { spaces, omitted },
    };
    assert!(serde_json::to_vec(&reply).unwrap().len() < MAX_MESSAGE);
}
