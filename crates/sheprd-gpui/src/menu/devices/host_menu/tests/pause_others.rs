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
            assert_eq!(view.menu.page, Some(Page::Host), "the row is a switch");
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

#[gpui::test]
fn header_power_switch_toggles_pause_for_remote_devices_and_not_local(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = fixture_window(window, cx);
        add_host(&mut view);
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));

    // Local is never pausable, so its header has no power switch.
    view.update_in(cx, |view, window, cx| {
        view.open_host_menu(crate::endpoint::LOCAL, point(px(10.), px(10.)), window, cx);
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("host-menu-pause-switch").is_none());

    // A saved SSH device puts its power switch in the header instead of a row.
    view.update_in(cx, |view, window, cx| {
        view.dismiss_menu(window, cx);
        view.open_host_menu(HOST, point(px(10.), px(10.)), window, cx);
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(
        !SSH_ACTIONS
            .iter()
            .any(|(action, _)| *action == Action::Pause)
    );
    let header = cx.debug_bounds("host-menu-header").unwrap();
    let switch = cx.debug_bounds("host-menu-pause-switch").unwrap();
    assert!(
        switch.top() >= header.top()
            && switch.bottom() <= header.bottom()
            && switch.right() <= header.right(),
        "power switch {switch:?} should sit inside header {header:?}"
    );

    // Remaining toggle rows put their switches on the right of their labels.
    for action in [Action::Mute, Action::ServerKeybindings] {
        let index = SSH_ACTIONS.iter().position(|(a, _)| *a == action).unwrap();
        let label = cx
            .debug_bounds(format!("host-menu-label-{index}").leak())
            .unwrap();
        let toggle = cx
            .debug_bounds(format!("host-menu-switch-{index}").leak())
            .unwrap();
        assert!(
            toggle.left() >= label.right(),
            "{action:?} switch {toggle:?} should sit to the right of label {label:?}"
        );
    }

    // Clicking the header switch starts a pause request and keeps the sheet
    // open (the fixture profile is not in `herdr`'s catalog, so the background
    // write may already have failed and rolled back `device_paused`).
    assert_eq!(
        view.read_with(cx, |view, _| view.menu.pauses.last_wanted(HOST)),
        None
    );
    cx.simulate_mouse_down(switch.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(switch.center(), MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::Host));
        assert_eq!(
            view.menu.pauses.last_wanted(HOST),
            Some(true),
            "clicking header switch starts a pause request"
        );
    });

    // When the catalog reflects the device as paused, the Connection… row shows
    // the paused badge and clicking the header switch again requests resume.
    view.update(cx, |view, _| {
        view.menu.pauses.clear();
        view.endpoints[1].enabled = false;
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("host-menu-route").is_some());

    let switch = cx.debug_bounds("host-menu-pause-switch").unwrap();
    cx.simulate_mouse_down(switch.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(switch.center(), MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::Host));
        assert_eq!(
            view.menu.pauses.last_wanted(HOST),
            Some(false),
            "clicking header switch while paused starts a resume request"
        );
    });
}
