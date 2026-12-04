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
