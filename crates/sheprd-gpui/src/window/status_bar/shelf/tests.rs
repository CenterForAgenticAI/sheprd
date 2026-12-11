//! The status bar's shelf in a window: what leaves a full bar, what comes
//! back, and how the shelf opens and closes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::config::status_bar::{Button, Overflow};
use crate::sidebar::layout_tests::{fixture_window, full_draw};
use crate::window::SheprdWindow;
use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size};

/// Draws, lets the bar's measurement ask for its next frame, and draws again,
/// as a real window does when the bar's room changes.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, cx| {
            full_draw(window, cx).clear(cx);
            window.simulate_next_frame(cx);
        });
    }
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

/// A window whose Theme and Shortcuts buttons show, as they are hidden by
/// default, so the bar has every button to shelve.
fn labelled_window(
    window: &mut gpui::Window,
    cx: &mut gpui::Context<SheprdWindow>,
) -> SheprdWindow {
    let mut view = fixture_window(window, cx);
    view.config.status_bar.theme = Button::Label;
    view.config.status_bar.shortcuts = Button::Label;
    view
}

fn bar(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("connection-status")
        .expect("status bar drawn")
}

fn is_open(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.status_overflow.is_open())
}

/// Opens the shelf of a window `width` wide.
fn open_shelf(
    width: f32,
    cx: &mut TestAppContext,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(labelled_window);
    cx.simulate_resize(size(px(width), px(600.)));
    settle(cx);
    let chip = cx
        .debug_bounds("status-overflow")
        .expect("the +N button is drawn");
    cx.simulate_click(chip.center(), gpui::Modifiers::default());
    settle(cx);
    assert!(is_open(&view, cx));
    (view, cx)
}

/// A bar too narrow for its buttons moves the least important, Report issue
/// first, behind a "+N" button whose shelf draws them; a wide one keeps all.
#[gpui::test]
fn a_full_bar_moves_its_least_important_items_to_the_shelf(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(labelled_window);
    cx.simulate_resize(size(px(1400.), px(600.)));
    settle(cx);
    assert!(cx.debug_bounds("report-issue").is_some());
    assert!(cx.debug_bounds("status-overflow").is_none());

    cx.simulate_resize(size(px(560.), px(600.)));
    settle(cx);
    let bar = bar(cx);
    let chip = cx
        .debug_bounds("status-overflow")
        .expect("the +N button is drawn");
    assert!(chip.right() <= bar.right());
    assert!(
        cx.debug_bounds("report-issue").is_none(),
        "Report issue leaves first, and its measuring copy draws nothing"
    );
    let version = cx.debug_bounds("status-version").expect("version stays");
    assert!(version.right() <= bar.right());

    cx.simulate_click(chip.center(), gpui::Modifiers::default());
    settle(cx);
    assert!(is_open(&view, cx));
    let shelf = cx.debug_bounds("status-shelf").expect("the shelf opens");
    assert!(shelf.bottom() <= bar.top(), "the shelf rises above the bar");
    assert!(shelf.left() >= px(0.) && shelf.right() <= px(560.));
    let issue = cx
        .debug_bounds("report-issue")
        .expect("the shelf draws what left the bar");
    assert!(shelf.contains(&issue.center()));

    cx.simulate_resize(size(px(1400.), px(600.)));
    settle(cx);
    assert!(cx.debug_bounds("status-overflow").is_none());
    assert!(cx.debug_bounds("status-shelf").is_none());
    assert!(!is_open(&view, cx));
}

/// `overflow = "shrink"` keeps every item in the bar, as before the shelf.
#[gpui::test]
fn a_shrinking_bar_keeps_every_item(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(labelled_window);
    view.update(cx, |view, _| {
        view.config.status_bar.overflow = Overflow::Shrink
    });
    cx.simulate_resize(size(px(560.), px(600.)));
    settle(cx);
    assert!(cx.debug_bounds("status-overflow").is_none());
    assert!(cx.debug_bounds("report-issue").is_some());
}

/// A menu opened from the shelf closes the shelf, so its window-wide click
/// shield does not sit over the menu and eat the next click.
#[gpui::test]
fn an_item_clicked_on_the_shelf_closes_it(cx: &mut TestAppContext) {
    let (view, cx) = open_shelf(560., cx);
    let theme = cx
        .debug_bounds("status-theme")
        .expect("Theme waits on the shelf");
    cx.simulate_click(theme.center(), gpui::Modifiers::default());
    settle(cx);
    assert!(!is_open(&view, cx));
    assert!(cx.debug_bounds("status-shelf").is_none());
    assert_eq!(
        view.read_with(cx, |view, _| view.menu.page),
        Some(crate::menu::Page::Themes),
        "the item still acted on the click"
    );
}

/// Escape closes the shelf, from the terminal as from the bar.
#[gpui::test]
fn escape_closes_the_shelf(cx: &mut TestAppContext) {
    let (view, cx) = open_shelf(560., cx);
    cx.update(|window, cx| {
        window.focus(&view.read(cx).focus.clone(), cx);
        window.dispatch_keystroke(crate::keymap::parse_keystroke("escape").unwrap(), cx);
    });
    settle(cx);
    assert!(!is_open(&view, cx));
    assert!(cx.debug_bounds("status-shelf").is_none());
}

/// Shelved items keep being measured while the shelf is closed, so buttons
/// that switch to icons, and now fit, come back to the bar.
#[gpui::test]
fn shelved_buttons_that_shrink_come_back(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(labelled_window);
    let shelved = |cx: &mut VisualTestContext| {
        ["status-theme", "status-keybinds", "report-issue"]
            .into_iter()
            .filter(|id| cx.debug_bounds(id).is_none())
            .count()
    };
    let mut width = 1400.;
    cx.simulate_resize(size(px(width), px(600.)));
    settle(cx);
    // Narrow the window until a labelled button leaves the bar.
    while shelved(cx) == 0 {
        width -= 20.;
        assert!(
            width > 300.,
            "a button leaves before the bar is this narrow"
        );
        cx.simulate_resize(size(px(width), px(600.)));
        settle(cx);
    }
    assert!(cx.debug_bounds("status-overflow").is_some());

    view.update(cx, |view, cx| {
        let bar = &mut view.config.status_bar;
        (bar.theme, bar.shortcuts, bar.report_issue) = (Button::Icon, Button::Icon, Button::Icon);
        cx.notify();
    });
    settle(cx);
    assert_eq!(shelved(cx), 0, "icons fit where the labels did not");
    assert!(cx.debug_bounds("status-overflow").is_none());
}

/// Devices opens its own popover on the press; the shelf it sits on stays
/// open under it, and a press elsewhere closes both.
#[gpui::test]
fn an_item_with_its_own_popover_keeps_the_shelf_open(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        for index in 0..3 {
            let mut endpoint = crate::endpoint::Endpoint::new(
                format!("ssh:build-{index}"),
                format!("build-{index}"),
                sheprd_client::ConnectTarget::Ssh {
                    target: format!("build-{index}.invalid"),
                    session: "default".into(),
                },
                true,
            );
            endpoint.never_connect();
            view.endpoints.push(endpoint);
        }
        view
    });
    // Narrow enough that Devices leaves the bar.
    cx.simulate_resize(size(px(460.), px(600.)));
    settle(cx);
    let chip = cx
        .debug_bounds("status-overflow")
        .expect("the +N button is drawn");
    cx.simulate_click(chip.center(), gpui::Modifiers::default());
    settle(cx);
    let hosts = cx
        .debug_bounds("hosts-status")
        .expect("Devices waits on the shelf");
    let shelf = cx.debug_bounds("status-shelf").expect("the shelf opens");
    assert!(shelf.contains(&hosts.center()));

    cx.simulate_click(hosts.center(), gpui::Modifiers::default());
    settle(cx);
    assert!(is_open(&view, cx), "the shelf stays under the popover");
    assert!(cx.debug_bounds("hosts-popover").is_some());

    cx.simulate_click(gpui::point(px(5.), px(5.)), gpui::Modifiers::default());
    settle(cx);
    assert!(!is_open(&view, cx));
    assert!(!view.read_with(cx, |view, _| view.hosts_popover));
    assert!(cx.debug_bounds("hosts-popover").is_none());
}

/// `[status_bar] device_tags` hides how tags stand with the phones.
#[gpui::test]
fn the_device_tags_item_follows_its_setting(cx: &mut TestAppContext) {
    use crate::{
        device_tags::DeviceTags,
        remote::{Health, Supervisor},
    };
    use sheprd_remote_control::control::{self, Device};

    let (view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(1400.), px(600.)));
    cx.update(|_, cx| {
        Supervisor::fixture(cx, Default::default(), |_, _| Err(control::Error::NoAnswer));
        let phone = Device {
            id: control::DeviceId("phone".into()),
            name: "Phone".into(),
            created_ms: 0,
            last_seen_ms: None,
            push: true,
            connected: false,
            via: None,
            hosts: Vec::new(),
            share_github: true,
        };
        Supervisor::set_health(cx, Health::Off, Some(vec![phone]));
        cx.set_global(DeviceTags::default());
        DeviceTags::set(cx, "a", vec!["work".into()]);
    });
    settle(cx);
    assert!(cx.debug_bounds("device-tags-status").is_some());
    view.update(cx, |view, cx| {
        view.config.status_bar.device_tags = false;
        cx.notify();
    });
    settle(cx);
    assert!(cx.debug_bounds("device-tags-status").is_none());
}
