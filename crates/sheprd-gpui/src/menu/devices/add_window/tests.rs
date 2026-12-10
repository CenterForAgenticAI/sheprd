use super::{Page, SheprdWindow, is_open as add_device_window_open, key_bindings};
use crate::sidebar::layout_tests::{fixture_window, full_draw};
use gpui::{Entity, TestAppContext, VisualTestContext};

/// The main window, with Add Device opened from it as the Devices picker
/// does, and the Add Device window's own context.
fn open(
    cx: &mut TestAppContext,
) -> (
    Entity<SheprdWindow>,
    &mut VisualTestContext,
    &'static mut VisualTestContext,
) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (view, main) = cx.add_window_view(fixture_window);
    main.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_menu(window, cx);
            view.menu.page = Some(Page::Devices);
            // As the picker's Add Device row does, past the guard that
            // keeps it from a fixture's socket connection.
            view.open_add_device(window, cx);
        });
    });
    let add = crate::menu::devices::add_device_test_window(&view, main);
    (view, main, add)
}

fn target(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let setup = view.read(cx).menu.add.device_setup.as_ref()?;
        Some(setup.fields[0].read(cx).text().to_owned())
    })
}

#[gpui::test]
fn add_device_opens_its_own_window_and_leaves_the_main_one_usable(cx: &mut TestAppContext) {
    let (view, main, add) = open(cx);
    assert_eq!(main.windows().len(), 2);
    assert!(add.debug_bounds("device-setup-dialog").is_some());
    // The main window holds no dialog: its picker closed, and its terminal
    // keeps the keys.
    main.update(|window, cx| {
        let view = view.read(cx);
        assert!(view.menu.page.is_none());
        assert!(view.focus.is_focused(window));
    });
    main.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(main.debug_bounds("menu-overlay").is_none());
    // The window's target field has the keys.
    add.update(|window, cx| {
        let setup = view.read(cx).menu.add.device_setup.as_ref().unwrap();
        assert!(setup.fields[0].read(cx).focus.is_focused(window));
    });
    add.simulate_input("dev@box");
    assert_eq!(target(&view, main).as_deref(), Some("dev@box"));
}

#[gpui::test]
fn other_menus_in_the_main_window_keep_the_add_device_form(cx: &mut TestAppContext) {
    let (view, main, add) = open(cx);
    add.simulate_input("dev@box");
    main.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.open_menu(window, cx));
            view.dismiss_menu(window, cx);
        });
    });
    main.run_until_parked();
    assert_eq!(target(&view, main).as_deref(), Some("dev@box"));
    assert!(main.update(|_, cx| add_device_window_open(&view, cx)));
}

#[gpui::test]
fn opening_add_device_again_brings_its_window_forward(cx: &mut TestAppContext) {
    let (view, main, add) = open(cx);
    add.simulate_input("dev@box");
    main.update(|window, cx| view.update(cx, |view, cx| view.reopen_add_device(window, cx)));
    main.run_until_parked();
    assert_eq!(main.windows().len(), 2);
    assert_eq!(target(&view, main).as_deref(), Some("dev@box"));
}

#[gpui::test]
fn escape_closes_the_window_and_drops_the_forms(cx: &mut TestAppContext) {
    let (view, main, add) = open(cx);
    add.simulate_keystrokes("escape");
    main.run_until_parked();
    assert_eq!(main.windows().len(), 1);
    assert!(target(&view, main).is_none());
    main.update(|_, cx| assert!(view.read(cx).menu.add.page.is_none()));
}

#[gpui::test]
fn the_window_close_key_closes_it(cx: &mut TestAppContext) {
    let (view, main, add) = open(cx);
    let close = if crate::controls::CTRL_SHORTCUTS {
        "ctrl-w"
    } else {
        "cmd-w"
    };
    add.simulate_keystrokes(close);
    main.run_until_parked();
    assert!(!main.update(|_, cx| add_device_window_open(&view, cx)));
    assert!(target(&view, main).is_none());
}

#[gpui::test]
fn closing_the_window_from_its_title_bar_drops_the_forms(cx: &mut TestAppContext) {
    let (view, main, add) = open(cx);
    add.simulate_input("dev@box");
    // As the title bar's close button does.
    add.update(|window, _| window.remove_window());
    main.run_until_parked();
    assert_eq!(main.windows().len(), 1);
    assert!(target(&view, main).is_none());
    // Opening it again starts a fresh form in a new window.
    main.update(|window, cx| view.update(cx, |view, cx| view.reopen_add_device(window, cx)));
    let add = crate::menu::devices::add_device_test_window(&view, main);
    assert!(add.debug_bounds("device-setup-dialog").is_some());
    assert_eq!(target(&view, main).as_deref(), Some(""));
}
