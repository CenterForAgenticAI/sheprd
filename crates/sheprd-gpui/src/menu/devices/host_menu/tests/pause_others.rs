use super::*;

const HOST_B: &str = "ssh:fedcba9876543210fedcba9876543210";

#[gpui::test]
fn local_menu_omits_pause_others_without_pausable_remotes(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = fixture_window(window, cx);
        view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_host_menu(crate::endpoint::LOCAL, point(px(10.), px(10.)), window, cx);
        });
    });
    view.read_with(cx, |view, _| {
        assert_eq!(host(view).actions(), super::super::LOCAL_ACTIONS);
    });
}

#[gpui::test]
fn local_menu_pauses_all_but_local_then_resumes_them(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = fixture_window(window, cx);
        add_host(&mut view);
        view.endpoints.push(crate::endpoint::Endpoint::new(
            HOST_B.into(),
            "build-b".into(),
            sheprd_client::ConnectTarget::Ssh {
                target: "penso@box-b".into(),
                session: "default".into(),
            },
            true,
        ));
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_host_menu(crate::endpoint::LOCAL, point(px(10.), px(10.)), window, cx);
            assert_eq!(
                host(view).actions(),
                super::super::LOCAL_ACTIONS_WITH_REMOTES
            );
            view.activate_host_menu(Action::PauseOthers, window, cx);
            assert_eq!(view.menu.page, Some(Page::Host), "the row is a checkbox");
            assert!(!view.device_paused(crate::endpoint::LOCAL));
            assert!(view.device_paused(HOST));
            assert!(view.device_paused(HOST_B));

            view.activate_host_menu(Action::PauseOthers, window, cx);
            assert!(!view.device_paused(crate::endpoint::LOCAL));
            assert!(!view.device_paused(HOST));
            assert!(!view.device_paused(HOST_B));
        });
    });
}
