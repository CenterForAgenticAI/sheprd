use super::*;
use crate::{finish_alerts::FinishAlerts, menu::workspace::popover::Label};
use std::sync::Arc;

/// A space with agents, one or several, offers an alert for when they
/// finish, then to cancel it; one with none offers neither.
#[gpui::test]
fn the_menu_asks_for_an_alert_when_the_space_finishes(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = sidebar::layout_tests::fixture_window(window, cx);
        view.live.status = crate::state::ConnectionStatus::Connected;
        let mut snapshot = sidebar::layout_tests::snapshot(1);
        snapshot.agents[1].workspace_id = "w0".into();
        view.live.snapshot = Some(Arc::new(snapshot));
        view
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let row = |view: &SheprdWindow| {
                view.workspace_items()
                    .into_iter()
                    .find(|(action, _)| matches!(action, WorkspaceMenuAction::Alert(_)))
            };
            for (on, label) in [(true, Label::ALERT), (false, Label::CANCEL_ALERT)] {
                let action = WorkspaceMenuAction::Alert(on);
                view.open_workspace_menu("w0", Default::default(), window, cx);
                assert_eq!(row(view), Some((action, label)));
                let (target, _) = view.menu.space_alert.clone().unwrap();
                view.activate_workspace_menu(action, window, cx);
                assert!(view.menu.page.is_none());
                assert!(view.flash.is_some(), "the row says what changed");
                assert_eq!(FinishAlerts::waits(cx, &target), on);
            }
            Arc::make_mut(view.live.snapshot.as_mut().unwrap())
                .agents
                .clear();
            view.open_workspace_menu("w0", Default::default(), window, cx);
            assert_eq!(row(view), None, "no agent");
        })
    });
}
