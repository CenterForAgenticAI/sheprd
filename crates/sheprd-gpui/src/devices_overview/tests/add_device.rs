use super::*;
use crate::menu::Page;
use sheprd_client::ConnectTarget;

#[gpui::test]
fn isolated_windows_cannot_open_device_setup(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    for target in [
        ConnectTarget::Socket("/unused-layout-test.sock".into()),
        ConnectTarget::Session {
            name: "default".into(),
            development: true,
        },
    ] {
        cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.endpoints[0].connection.target = target;
            })
        });
        open(&view, cx);
        let add = cx.debug_bounds("devices-add").unwrap();
        cx.simulate_click(add.center(), gpui::Modifiers::none());
        draw(cx);
        cx.update(|_, cx| assert!(!crate::menu::devices::add_device_window_open(&view, cx)));
        // The dispatch itself also guards keyboard and stale-frame callers.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_device_setup(window, cx);
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert!(!crate::menu::devices::add_device_window_open(&view, cx)));
    }
}

#[gpui::test]
fn add_device_opens_the_platforms_setup_form(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.endpoints[0].connection.target = ConnectTarget::Session {
                name: "default".into(),
                development: false,
            };
        })
    });
    open(&view, cx);
    let add = cx.debug_bounds("devices-add").unwrap();
    cx.simulate_click(add.center(), gpui::Modifiers::none());
    draw(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.add_device_page(), Some(Page::AddDevice));
    });
    // In a window of its own, on the SSH form.
    let add = crate::menu::devices::add_device_test_window(&view, cx);
    assert!(add.debug_bounds("device-setup-dialog").is_some());
}
