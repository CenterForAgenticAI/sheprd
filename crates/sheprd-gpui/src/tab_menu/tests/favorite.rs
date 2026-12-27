//! The tab menu's row that stars the tab's agent.
use super::*;

/// The fixture's agent `w1:p1` in `w1:t1`, and a tab `w1:t2` with none.
fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let mut snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    let mut tab = snapshot.tabs[0].clone();
    tab.tab_id = "w1:t2".into();
    tab.focused = false;
    snapshot.tabs.push(tab);
    let (view, cx) = cx.add_window_view(move |window, cx| {
        crate::bind_keys(cx);
        let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
        view.live.snapshot = Some(Arc::new(snapshot));
        view.live.status = crate::state::ConnectionStatus::Connected;
        view
    });
    cx.update(|_, cx| AgentFavorites::install(cx));
    (view, cx)
}

/// The rows of `tab`'s menu, once opened.
fn rows(view: &Entity<SheprdWindow>, tab: &str, cx: &mut VisualTestContext) -> Vec<Action> {
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.agent_favorites = AgentFavorites::current(cx);
            v.dismiss_menu(window, cx);
            v.open_tab_menu(tab, None, Point::default(), window, cx);
            v.menu.tab.as_ref().unwrap().actions()
        })
    })
}

#[gpui::test]
fn a_tabs_agent_is_starred_and_unstarred_from_its_menu(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    for (offered, starred) in [(Action::Favorite, true), (Action::Unfavorite, false)] {
        assert_eq!(
            rows(&view, "w1:t1", cx)[..3],
            [Action::NewTab, Action::Rename, offered]
        );
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.activate_tab_menu(offered, window, cx);
                assert_eq!(v.menu.page, None, "the menu closes");
                let device = &v.endpoints[v.selected_endpoint].id;
                assert_eq!(
                    AgentFavorites::current(cx).contains(device, "w1:p1"),
                    starred
                );
            })
        });
    }
}

#[gpui::test]
fn a_tab_without_an_agent_has_no_favorite_row(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let rows = rows(&view, "w1:t2", cx);
    assert!(!rows.contains(&Action::Favorite) && !rows.contains(&Action::Unfavorite));
}

#[gpui::test]
fn a_tab_with_several_agents_stars_its_focused_one(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |v, _| {
        let snapshot = Arc::make_mut(v.live.snapshot.as_mut().unwrap());
        let mut other = snapshot.agents[0].clone();
        other.pane_id = "w1:p2".into();
        other.focused = true;
        snapshot.agents[0].focused = false;
        snapshot.agents.push(other);
        assert_eq!(v.tab_favorite("w1", "w1:t1").unwrap().key, "w1:p2");
        let snapshot = Arc::make_mut(v.live.snapshot.as_mut().unwrap());
        snapshot.agents[1].focused = false;
        assert_eq!(v.tab_favorite("w1", "w1:t1").unwrap().key, "w1:p1");
    });
}

/// A layout's own menu names the agent as the agents list does.
#[gpui::test]
fn a_layouts_menu_stars_a_listed_agent(cx: &mut TestAppContext) {
    use crate::sidebar::hosted;
    let (view, cx) = window(cx);
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            let device = v.endpoints[v.selected_endpoint].id.clone();
            for (pane, favorite, starred) in [
                ("gone", true, false),
                ("w1:p1", true, true),
                ("w1:p1", false, false),
            ] {
                let action = hosted::Action::SetFavorite {
                    endpoint: Some(device.clone()),
                    pane: pane.into(),
                    favorite,
                };
                v.hosted_action(action, window, cx);
                assert_eq!(AgentFavorites::current(cx).contains(&device, pane), starred);
            }
        })
    });
}
