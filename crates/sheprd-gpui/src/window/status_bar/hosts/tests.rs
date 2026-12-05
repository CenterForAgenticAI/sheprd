#![allow(clippy::unwrap_used)]

use crate::{
    SheprdWindow,
    devices_overview::Link,
    endpoint::Endpoint,
    sidebar::layout_tests::{fixture_window, full_draw},
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use sheprd_client::ConnectTarget;

/// A window listing this computer and `hosts` SSH hosts, none connected;
/// the last one disabled.
fn window(cx: &mut TestAppContext, hosts: usize) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.add_window_view(move |window, cx| {
        let mut view = fixture_window(window, cx);
        for index in 0..hosts {
            let mut endpoint = Endpoint::new(
                format!("ssh:build-{index}"),
                format!("build-{index}"),
                ConnectTarget::Ssh {
                    target: format!("build-{index}.invalid"),
                    session: "default".into(),
                },
                index + 1 < hosts,
            );
            endpoint.never_connect();
            view.endpoints.push(endpoint);
        }
        view
    })
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn press(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn one_other_device_shows_no_item(cx: &mut TestAppContext) {
    let (_, cx) = window(cx, 1);
    draw(cx);
    assert!(cx.debug_bounds("connection-status").is_some());
    assert!(cx.debug_bounds("hosts-status").is_none());
}

#[gpui::test]
fn the_item_counts_devices_and_can_be_turned_off(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, 3);
    draw(cx);
    assert!(cx.debug_bounds("hosts-status").is_some());
    let links = view.read_with(cx, |view, _| view.host_links());
    let links: Vec<Link> = links.into_iter().map(|(_, link)| link).collect();
    assert_eq!(links.len(), 3);
    assert!(!links[..2].contains(&Link::Online));
    assert_eq!(links[2], Link::Disabled);

    view.update(cx, |view, _| view.config.status_bar.hosts = false);
    draw(cx);
    assert!(cx.debug_bounds("hosts-status").is_none());
}

#[gpui::test]
fn the_popover_lists_waiting_devices_and_a_row_shows_its_device(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, 3);
    draw(cx);
    assert!(cx.debug_bounds("hosts-popover").is_none());
    press(cx, "hosts-status");
    assert!(cx.debug_bounds("hosts-popover").is_some());
    for index in 1..=3 {
        let row = format!("hosts-popover-row-{index}");
        assert!(
            cx.debug_bounds(Box::leak(row.into_boxed_str())).is_some(),
            "row {index}"
        );
    }
    assert!(cx.debug_bounds("hosts-popover-overview").is_some());

    // A second press on the item closes it rather than opening it again.
    press(cx, "hosts-status");
    assert!(cx.debug_bounds("hosts-popover").is_none());

    press(cx, "hosts-status");
    press(cx, "hosts-popover-row-2");
    assert!(cx.debug_bounds("hosts-popover").is_none());
    let selected = view.read_with(cx, |view, _| {
        view.endpoints[view.selected_endpoint].id.clone()
    });
    assert_eq!(selected, "ssh:build-1");
}

#[gpui::test]
fn a_paused_device_this_window_cannot_resume_is_only_listed(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, 3);
    draw(cx);
    press(cx, "hosts-status");
    let before = view.read_with(cx, |view, _| view.selected_endpoint);
    // The last host is paused; this fixture keeps no catalog to resume it in.
    assert!(!view.read_with(cx, |view, _| view.device_pausable("ssh:build-2")));
    press(cx, "hosts-popover-row-3");
    assert!(
        cx.debug_bounds("hosts-popover").is_some(),
        "the press does nothing"
    );
    assert_eq!(view.read_with(cx, |view, _| view.selected_endpoint), before);
}

#[gpui::test]
fn a_long_list_scrolls_and_keeps_the_overview_link_in_reach(cx: &mut TestAppContext) {
    let (_, cx) = window(cx, 40);
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    draw(cx);
    press(cx, "hosts-status");
    let list = cx.debug_bounds("hosts-popover-list").unwrap();
    assert!(list.size.height <= gpui::px(super::LIST_HEIGHT), "{list:?}");
    let link = cx.debug_bounds("hosts-popover-overview").unwrap();
    let window = cx.update(|window, _| window.viewport_size());
    assert!(
        link.bottom() <= window.height && link.top() >= gpui::px(0.),
        "{link:?}"
    );
}

#[gpui::test]
fn a_row_leaves_an_activity_page_for_the_reconnect_card(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, 3);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.sidebar_style.activity_bar = true;
            view.show_activity_panel(crate::sidebar::ActivityPanel::Overview, window, cx);
        })
    });
    draw(cx);
    let section = view.read_with(cx, |view, _| view.activity_section());
    assert_eq!(section, Some(crate::sidebar::ActivityPanel::Overview));
    press(cx, "hosts-status");
    press(cx, "hosts-popover-row-1");
    assert_eq!(view.read_with(cx, |view, _| view.activity_section()), None);
    let selected = view.read_with(cx, |view, _| {
        view.endpoints[view.selected_endpoint].id.clone()
    });
    assert_eq!(selected, "ssh:build-0");
}
