use super::*;
use gpui::{Entity, Render, size};

/// Draws the menu bar across the top of the window above a sidebar and the
/// hosted main body, with the full-window overlay on top, as Moonframe does.
struct HostedMenuBarShell {
    view: Entity<SheprdWindow>,
    sidebar_width: f32,
    mount_menu_bar: bool,
}

impl Render for HostedMenuBarShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizes = self.view.read(cx).region_sizes(window);
        let menu_bar = self.mount_menu_bar.then(|| {
            self.view.update(cx, |view, cx| {
                view.render_region(Region::MenuBar, window, cx)
            })
        });
        let overlay = self.view.update(cx, |view, cx| {
            view.render_region(Region::Overlay, window, cx)
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .when_some(menu_bar, |root, menu_bar| {
                root.child(
                    div()
                        .w_full()
                        .h(px(sizes.menu_bar))
                        .flex_none()
                        .child(menu_bar),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().w(px(self.sidebar_width)).flex_none())
                    .child(div().flex_1().min_w_0().child(self.view.clone())),
            )
            .child(div().absolute().inset_0().child(overlay))
    }
}

#[gpui::test]
fn a_hosted_menu_bar_spans_the_window_top_and_clears_header_top(cx: &mut TestAppContext) {
    let (shell, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
            view.config.header_layout = crate::config::HeaderLayout::TwoRows;
            view.hosted = true;
            view.menu_bar_visible = true;
            view
        });
        HostedMenuBarShell {
            view,
            sidebar_width: 300.,
            mount_menu_bar: true,
        }
    });
    let view = shell.read_with(cx, |shell, _| shell.view.clone());
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));

    view.update_in(cx, |view, window, cx| {
        let bar_height = view.application_bar_height(window);
        let expected = if crate::menus::IN_WINDOW {
            bar_height
        } else {
            0.
        };
        let sizes = view.region_sizes(window);
        assert_eq!(sizes.menu_bar, expected);
        assert_eq!(sizes.header_top, 0.);

        view.command(crate::Command::ToggleZenMode, window, cx);
        let zen_sizes = view.region_sizes(window);
        assert_eq!(zen_sizes.menu_bar, 0.);
        assert_eq!(zen_sizes.header_top, 0.);

        view.command(crate::Command::ToggleZenMode, window, cx);
        view.menu_bar_visible = false;
        let hidden_sizes = view.region_sizes(window);
        assert_eq!(hidden_sizes.menu_bar, 0.);
        assert_eq!(hidden_sizes.header_top, 0.);

        view.menu_bar_visible = true;
    });

    if !crate::menus::IN_WINDOW {
        return;
    }

    shell.update(cx, |_, cx| cx.notify());
    cx.update(|window, cx| window.draw(cx).clear(cx));

    // The menu bar starts at the window's left edge, not after the 300px sidebar.
    let bar = cx.debug_bounds("application-menu-bar").unwrap();
    let body = cx.debug_bounds("window-body").unwrap();
    let file = cx.debug_bounds("application-menu-File").unwrap();
    assert_eq!(bar.left(), px(0.));
    assert_eq!(bar.top(), px(0.));
    assert_eq!(bar.size.width, px(1200.));
    assert_eq!(body.left(), px(300.));
    assert!(file.left() < px(300.));

    // Opening File hangs the dropdown directly under the left-aligned heading,
    // not shifted right to the body column.
    cx.simulate_click(file.center(), Default::default());
    shell.update(cx, |_, cx| cx.notify());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let panel = cx.debug_bounds("application-menu-panel").unwrap();
    assert!(
        (panel.left() - file.left()).abs() <= px(1.),
        "panel {:?} did not align under File {:?}",
        panel,
        file
    );
    assert!(
        (panel.top() - bar.bottom()).abs() <= px(1.),
        "panel {:?} did not hang under menu bar {:?}",
        panel,
        bar
    );
}

#[gpui::test]
fn removing_the_menu_bar_region_restores_the_body_fallback(cx: &mut TestAppContext) {
    let (shell, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
            view.config.header_layout = crate::config::HeaderLayout::TwoRows;
            view.hosted = true;
            view.menu_bar_visible = true;
            view
        });
        HostedMenuBarShell {
            view,
            sidebar_width: 300.,
            mount_menu_bar: true,
        }
    });
    let view = shell.read_with(cx, |shell, _| shell.view.clone());
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(view.read_with(cx, |view, _| view.hosted_menu_bar));

    // Reloading a custom layout that omits `region "menu_bar"` must clear
    // `hosted_menu_bar` and restore the body menu bar and `header_top`.
    shell.update(cx, |shell, cx| {
        shell.mount_menu_bar = false;
        cx.notify();
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(!view.read_with(cx, |view, _| view.hosted_menu_bar));
    cx.update(|window, cx| window.draw(cx).clear(cx));

    view.update_in(cx, |view, window, _| {
        let expected = if crate::menus::IN_WINDOW {
            view.application_bar_height(window)
        } else {
            0.
        };
        assert_eq!(view.region_sizes(window).header_top, expected);
    });
    if crate::menus::IN_WINDOW {
        let bar = cx.debug_bounds("application-menu-bar").unwrap();
        assert_eq!(bar.left(), px(300.));
        assert!(bar.size.height > px(0.));
    }

    // Re-mounting `region "menu_bar"` on the same `Host` moves it back to the
    // full-width window top.
    shell.update(cx, |shell, cx| {
        shell.mount_menu_bar = true;
        cx.notify();
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(view.read_with(cx, |view, _| view.hosted_menu_bar));
    shell.update(cx, |_, cx| cx.notify());
    cx.update(|window, cx| window.draw(cx).clear(cx));

    view.update_in(cx, |view, window, _| {
        assert_eq!(view.region_sizes(window).header_top, 0.);
    });
    if crate::menus::IN_WINDOW {
        let bar = cx.debug_bounds("application-menu-bar").unwrap();
        assert_eq!(bar.left(), px(0.));
        assert_eq!(bar.size.width, px(1200.));
    }
}
