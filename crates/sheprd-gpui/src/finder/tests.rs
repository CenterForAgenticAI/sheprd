use super::*;
use crate::sidebar::{SpacePull, layout_tests::snapshot};

#[gpui::test]
fn pane_links_resolve_before_leaving_the_current_space(cx: &mut gpui::TestAppContext) {
    use crate::{
        browser::{Shown, Store},
        chat::screen_link::target,
        core_terminals::tests::commands::window_with_split,
    };

    let (view, cx, tab) = window_with_split(cx, &["t13d"]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let host = view.endpoints[0].id.clone();
            let scope = crate::browser::scope(&view.endpoints[0]);
            let (workspace, first) = Store::update(cx, |store| {
                let workspace = store.keep_workspace(&scope, "project", "", false).unwrap();
                let first = store.open(scope, &workspace, None, None).unwrap();
                assert!(store.move_to_workspace(tab, &workspace));
                (workspace, first)
            });
            view.refresh_core_session(cx);
            assert!(view.focus_kept_workspace(&workspace, cx));
            for (link, named) in [
                ("sheprd://chat/t13d", None),
                ("sheprd://term/core:t13d", Some(host.as_str())),
            ] {
                view.show_browser_tab(first, window, cx);
                view.open_place(named, &target(link).unwrap(), window, cx);
                assert_eq!(view.kept_in_front(), Some(workspace.as_str()));
                assert_eq!(
                    view.group_shown(view.active_group().unwrap(), cx),
                    Shown::Page(tab)
                );
                assert!(view.pending_navigation.is_none());
            }
            for (link, named) in [
                ("sheprd://chat/t404", None),
                ("sheprd://chat/w1:p404", None),
                ("sheprd://workspace/gone", None),
                ("sheprd://changes/gone", Some(host.as_str())),
                ("sheprd://chat/w1:p1", Some("missing-host")),
            ] {
                view.open_place(named, &target(link).unwrap(), window, cx);
                assert_eq!(view.kept_in_front(), Some(workspace.as_str()));
                assert!(view.pending_navigation.is_none());
            }

            view.open_place(None, &target("sheprd://chat/w1:p1").unwrap(), window, cx);
            assert_eq!(
                view.pending_navigation,
                Some(NavigationTarget::Pane("w1:p1".into()))
            );
        });
    });
}

#[gpui::test]
fn a_saved_terminal_in_another_scope_or_a_gone_workspace_cannot_take_focus(
    cx: &mut gpui::TestAppContext,
) {
    use crate::{browser::Store, core_terminals::tests::commands::window_with_split};

    let (view, cx, tab) = window_with_split(cx, &["t7"]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let target = NavigationTarget::Pane("t7".into());
            let original = view.endpoints[0].connection.target.clone();
            view.endpoints[0].connection.target = ConnectTarget::Socket("other.sock".into());
            view.open_place(None, &target, window, cx);
            assert!(view.pending_navigation.is_none());
            view.endpoints[0].connection.target = original;
            assert!(Store::update(cx, |store| store.move_to_workspace(tab, "gone")));
            view.open_place(None, &target, window, cx);
            assert!(view.pending_navigation.is_none());
        });
    });
}

#[test]
fn every_space_and_agent_gets_a_line_with_its_link() {
    let snapshot = snapshot(6);
    let mut session = crate::session_model::of_snapshot(&snapshot);
    session.workspaces.truncate(2);
    let (first, second) = (
        session.workspaces[0].id.clone(),
        session.workspaces[1].id.clone(),
    );
    session.workspaces[0].label = "Landing page".into();
    session.workspaces[0].branch = Some("feat/analytics".into());
    session.workspaces[0].cwd = "/src/site".into();
    session.workspaces[0].keeper = Keeper::App;
    session.agents.truncate(1);
    session.agents[0].workspace.clone_from(&first);
    session.agents[0].name = "Count visits".into();
    session.agents[0].identity = Some("claude".into());
    session.agents[0].pane = "t7".into();
    session.agents[0].status = AgentStatus::Blocked;
    let pulls = SpacePulls::from([(
        first.clone(),
        vec![SpacePull {
            number: 2206,
            title: "Add analytics".into(),
        }],
    )]);
    let lines = places(&session, &pulls, ("ssh:studio", "studio"), |id| {
        id == second
    });
    assert_eq!(
        lines[0],
        format!(
            "- space Landing page · branch feat/analytics · PR #2206 Add analytics · \
             /src/site · studio · sheprd://workspace/{first}?on=ssh:studio"
        )
    );
    assert_eq!(
        lines[1],
        "- Count visits · claude · needs the person · space Landing page · studio · \
         sheprd://chat/core:t7?on=ssh:studio"
    );
    assert!(
        lines[2].contains(" · closed · sheprd://workspace/"),
        "{}",
        lines[2]
    );
}
