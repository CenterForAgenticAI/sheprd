use super::*;
use crate::{agent_favorites::AgentFavorites, menu::workspace::popover::Label};
use std::sync::Arc;

/// A space with one agent offers to star it, then to unstar it; one with
/// several, or none, offers neither.
#[gpui::test]
fn the_menu_stars_the_spaces_only_agent(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = sidebar::layout_tests::fixture_window(window, cx);
        view.live.status = crate::state::ConnectionStatus::Connected;
        view.live.snapshot = Some(Arc::new(sidebar::layout_tests::snapshot(1)));
        view
    });
    cx.update(|window, cx| {
        AgentFavorites::install(cx);
        view.update(cx, |view, cx| {
            let agent = view.live.snapshot.as_ref().unwrap().agents[0].clone();
            let device = view.endpoints[view.selected_endpoint].id.clone();
            let row = |view: &SheprdWindow| {
                view.workspace_items()
                    .into_iter()
                    .find(|(action, _)| matches!(action, WorkspaceMenuAction::Favorite(_)))
            };
            for (favorite, label) in [(true, Label::FAVORITE), (false, Label::UNFAVORITE)] {
                let action = WorkspaceMenuAction::Favorite(favorite);
                view.open_workspace_menu(&agent.workspace_id, Default::default(), window, cx);
                assert_eq!(row(view), Some((action, label)));
                view.activate_workspace_menu(action, window, cx);
                assert!(view.menu.page.is_none());
                assert!(view.flash.is_some(), "the row says what changed");
                view.agent_favorites = AgentFavorites::current(cx);
                assert_eq!(
                    view.agent_favorites.contains(&device, &agent.pane_id),
                    favorite
                );
            }

            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            let mut second = agent.clone();
            second.pane_id = "second".into();
            snapshot.agents.push(second);
            view.open_workspace_menu(&agent.workspace_id, Default::default(), window, cx);
            assert_eq!(row(view), None, "several agents");
            view.dismiss_menu(window, cx);

            // A plugin's view lists what it likes; the space still runs two.
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.agent_view_label = Some("mine".into());
            snapshot.agent_order = vec!["second".into()];
            view.open_workspace_menu(&agent.workspace_id, Default::default(), window, cx);
            assert_eq!(row(view), None, "several agents, one listed");
            view.dismiss_menu(window, cx);

            // And one it leaves out still runs.
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.agents.retain(|kept| kept.pane_id == agent.pane_id);
            snapshot.agent_order.clear();
            view.open_workspace_menu(&agent.workspace_id, Default::default(), window, cx);
            let offered = (WorkspaceMenuAction::Favorite(true), Label::FAVORITE);
            assert_eq!(row(view), Some(offered), "one agent, not listed");
            view.dismiss_menu(window, cx);

            Arc::make_mut(view.live.snapshot.as_mut().unwrap())
                .agents
                .clear();
            view.open_workspace_menu(&agent.workspace_id, Default::default(), window, cx);
            assert_eq!(row(view), None, "no agent");
        })
    });
}
