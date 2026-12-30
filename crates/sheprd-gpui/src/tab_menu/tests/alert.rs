//! The tab menu's row that asks for an alert when the tab's agent finishes.
use super::*;

#[gpui::test]
fn a_tabs_agent_is_watched_from_its_menu(cx: &mut TestAppContext) {
    let snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    let (view, cx) = cx.add_window_view(move |window, cx| {
        crate::bind_keys(cx);
        let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
        view.live.snapshot = Some(Arc::new(snapshot));
        view.live.status = crate::state::ConnectionStatus::Connected;
        view
    });
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            for (offered, waits) in [(Action::Alert, true), (Action::CancelAlert, false)] {
                v.open_tab_menu("w1:t1", None, Point::default(), window, cx);
                assert_eq!(v.menu.tab.as_ref().unwrap().actions()[3], offered);
                v.activate_tab_menu(offered, window, cx);
                assert_eq!(v.menu.page, None, "the menu closes");
                let starred = v.tab_favorite("w1", "w1:t1").unwrap();
                let target = finish_alerts::Target::agent(&starred);
                assert_eq!(FinishAlerts::waits(cx, &target), waits);
            }
        })
    });
}
