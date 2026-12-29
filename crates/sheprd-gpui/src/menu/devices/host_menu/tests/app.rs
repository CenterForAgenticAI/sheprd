use super::super::app::HostApp;
use super::*;
use sheprd_client::app_host::AppState;

fn open(cx: &mut TestAppContext) -> (gpui::Entity<crate::SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        add_host(&mut view);
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    view.update_in(cx, |view, window, cx| {
        view.open_host_menu(HOST, point(px(10.), px(10.)), window, cx)
    });
    (view, cx)
}

#[gpui::test]
fn the_menu_says_whether_the_devices_app_runs_and_starts_a_stopped_one(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |view, cx| {
        view.check_host_app_with(HOST, |_| Ok(AppState::Stopped), cx);
        assert_eq!(view.host_app(HOST), HostApp::Checking, "at once");
        view.start_host_app_with(HOST, |_| unreachable!(), cx);
        assert_eq!(view.host_app(HOST), HostApp::Checking, "not known yet");
    });
    cx.run_until_parked();
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("host-menu-app").is_some());
    view.update(cx, |view, cx| {
        assert_eq!(view.host_app(HOST), HostApp::Known(AppState::Stopped));
        view.start_host_app_with(
            HOST,
            |target| {
                assert_eq!(target, "penso@box");
                Ok(AppState::Running)
            },
            cx,
        );
        assert_eq!(view.host_app(HOST), HostApp::Starting, "at once");
        // A second ask, and a menu opened again, wait for the first.
        view.start_host_app_with(HOST, |_| unreachable!(), cx);
        view.check_host_app_with(HOST, |_| unreachable!(), cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert_eq!(view.host_app(HOST), HostApp::Known(AppState::Running));
        view.start_host_app_with(HOST, |_| unreachable!(), cx);
    });
}

#[gpui::test]
fn a_failed_start_can_be_tried_again(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |view, cx| {
        view.menu
            .host_apps
            .insert(HOST.into(), HostApp::Known(AppState::Stopped));
        view.start_host_app_with(HOST, |_| Err(sheprd_client::Error::ScriptTimeout), cx);
        assert_eq!(view.host_app(HOST), HostApp::Starting);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.host_app(HOST).can_start()));
}
