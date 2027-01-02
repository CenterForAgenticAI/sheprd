use super::*;

/// What has the main window's keys, which Add Device leaves alone.
fn main_focus(main: &mut gpui::VisualTestContext) -> Option<gpui::FocusHandle> {
    main.update(|window, cx| window.focused(cx))
}

/// Asserts the Add Device window closed, leaving the main window's focus
/// where it was.
fn closed(
    view: &gpui::Entity<SheprdWindow>,
    main: &mut gpui::VisualTestContext,
    focused: &Option<gpui::FocusHandle>,
) {
    main.run_until_parked();
    main.update(|window, cx| {
        assert!(!crate::menu::devices::add_device_window_open(view, cx));
        let view = view.read(cx);
        assert!(view.menu.add.device_setup.is_none());
        assert!(view.menu.add.page.is_none());
        assert_eq!(&window.focused(cx), focused);
    });
}

#[gpui::test]
fn saved_warning_stays_until_dismissed_and_wraps_in_a_narrow_window(cx: &mut gpui::TestAppContext) {
    let (view, main) = cx.add_window_view(fixture_window);
    let focused = main_focus(main);
    for width in [1000., 360.] {
        main.update(|window, cx| {
            view.update(cx, |view, cx| {
                let request = setup::Request::new("remote.test", "Remote", "").unwrap();
                open_form(view, Step::Saving(request, HostProbe::Running), cx);
                view.show_add_device(Page::AddDevice, window, cx);
                view.device_save_succeeded(setup::SaveOutcome::ExistingServer, cx);
                assert!(
                    view.menu
                        .add
                        .device_setup
                        .as_ref()
                        .unwrap()
                        .error()
                        .is_none()
                );
                assert!(view.flash.is_none());
                view.tick_flash(std::time::Instant::now() + std::time::Duration::from_secs(60));
                view.poll_device_setup(window, cx);
                assert!(matches!(step(view), Step::SavedWarning(text)
                    if Some(*text) == setup::SaveOutcome::ExistingServer.warning()));
            });
        });
        let cx = crate::menu::devices::add_device_test_window(&view, main);
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.)));
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        let warning = cx.debug_bounds("device-saved-warning").unwrap();
        let body = cx.debug_bounds("device-saved-warning-scroll").unwrap();
        let done = cx.debug_bounds("device-saved-done").unwrap();
        assert!(
            warning.size.height > gpui::px(32.),
            "full recovery advice must wrap"
        );
        assert!(warning.right() <= gpui::px(width));
        assert!(warning.origin.x >= gpui::px(0.));
        assert!(warning.bottom() <= body.bottom());
        assert!(done.origin.y >= body.bottom());
        cx.simulate_click(done.center(), Default::default());
        closed(&view, main, &focused);
    }
}

#[gpui::test]
fn failed_suite_keeps_existing_server_advice_and_offers_retry(cx: &mut gpui::TestAppContext) {
    let (view, main) = cx.add_window_view(fixture_window);
    main.update(|window, cx| {
        view.update(cx, |view, cx| {
            let target = sheprd_client::ConnectTarget::Ssh {
                target: "remote.test".into(),
                session: "default".into(),
            };
            open_form(
                view,
                Step::SuiteFailed {
                    target,
                    outcome: setup::SaveOutcome::ExistingServer,
                },
                cx,
            );
            view.menu
                .add
                .device_setup
                .as_mut()
                .unwrap()
                .record(Some("sheprd-acp".into()), None);
            view.show_add_device(Page::AddDevice, window, cx);
            view.poll_device_setup(window, cx);
        });
    });
    let cx = crate::menu::devices::add_device_test_window(&view, main);
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("device-existing-server-advice").is_some());
    assert!(cx.debug_bounds("device-suite-retry").is_some());
    assert!(cx.debug_bounds("device-saved-warning").is_some());
    assert!(cx.debug_bounds("device-saved-done").is_some());
}

#[gpui::test]
fn saved_warning_dismisses_with_enter_or_escape(cx: &mut gpui::TestAppContext) {
    let (view, main) = cx.add_window_view(fixture_window);
    let focused = main_focus(main);
    for key in ["enter", "escape"] {
        main.update(|window, cx| {
            view.update(cx, |view, cx| {
                open_form(view, Step::Saved, cx);
                view.show_add_device(Page::AddDevice, window, cx);
            })
        });
        let cx = crate::menu::devices::add_device_test_window(&view, main);
        // A field has the keys when the save finishes.
        cx.update(|window, cx| {
            let input = view.read(cx).menu.add.device_setup.as_ref().unwrap().fields[0]
                .read(cx)
                .focus
                .clone();
            window.focus(&input, cx);
        });
        // The main window's tick polls the save.
        main.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.device_save_succeeded(setup::SaveOutcome::ExistingServer, cx);
                view.poll_device_setup(window, cx);
            })
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(view.read(cx).menu.add.focus.is_focused(window));
            crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
        });
        cx.simulate_keystrokes(key);
        closed(&view, main, &focused);
    }
}

#[gpui::test]
fn ordinary_save_still_closes_without_an_acknowledgement(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            open_form(view, Step::Saved, cx);
            view.device_save_succeeded(setup::SaveOutcome::Ready, cx);
            view.poll_device_setup(window, cx);
            assert!(view.menu.add.device_setup.is_none());
        });
    });
}
