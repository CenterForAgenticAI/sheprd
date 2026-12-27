//! Windows and Linux: menus must not cost another row or displace the
//! minimize, maximize and close controls when tabs share the header.
use super::*;

#[gpui::test]
fn menu_and_window_buttons_share_the_tab_row(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = base_window(window, cx);
        view.config.show_window_controls = true;
        // The sidebar fixture lists workspaces but doesn't focus one. Give
        // the strip a real selection and enough tabs to exercise overflow.
        let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.focused_workspace_id = Some("w0".into());
        snapshot.focused_tab_id = Some("t0".into());
        for index in 2..5 {
            let mut tab = snapshot.tabs[1].clone();
            tab.tab_id = format!("t{index}");
            tab.number = index + 1;
            tab.label = format!("Implementation and review {index}");
            snapshot.tabs.push(tab);
        }
        view.live.status = crate::state::ConnectionStatus::Connected;
        view.focus.focus(window, cx);
        view
    });
    for (width, sidebar) in [(1440., true), (980., true), (640., false), (1440., false)] {
        view.update(cx, |view, cx| {
            view.sidebar_visible = sidebar;
            cx.notify();
        });
        cx.simulate_resize(size(px(width), px(650.)));
        draw(cx);
        draw(cx);
        let body = cx.debug_bounds("window-body").unwrap();
        let menu = cx.debug_bounds("header-menu").unwrap();
        let tabs = cx.debug_bounds("tab-scroller").unwrap();
        let close = cx.debug_bounds("window-close").unwrap();
        assert_eq!(
            cx.debug_bounds("application-menu-bar").unwrap().size.height,
            px(0.)
        );
        assert!(cx.debug_bounds("titlebar").is_none());
        assert!(menu.right() <= tabs.left() && tabs.right() <= close.left());
        assert!(close.right() <= px(width));
        let selected = cx.debug_bounds("tab-t0").unwrap();
        assert!(
            tabs.contains(&selected.center()),
            "{width}: {tabs:?}, {selected:?}"
        );
        for control in [menu, close] {
            assert!(control.center().y >= tabs.top() && control.center().y <= tabs.bottom());
        }
        view.update_in(cx, |view, window, _| {
            let sizes = view.region_sizes(window);
            assert_eq!((sizes.menu_bar, sizes.header_top), (0., 0.));
        });
        cx.simulate_click(menu.center(), Modifiers::none());
        draw(cx);
        assert!(cx.debug_bounds("application-menu-panel").is_some());
        assert_eq!(cx.debug_bounds("window-body").unwrap(), body);
        cx.simulate_keystrokes("f10");
        draw(cx);
        assert!(cx.debug_bounds("application-menu-panel").is_none());
    }
    view.update_in(cx, |view, window, cx| {
        view.command(Command::ToggleMenuBar, window, cx)
    });
    draw(cx);
    assert!(cx.debug_bounds("header-menu").is_none());
    assert!(cx.debug_bounds("window-close").is_some());
    cx.simulate_keystrokes("f10");
    draw(cx);
    assert!(cx.debug_bounds("application-menu-panel").is_some());
}
