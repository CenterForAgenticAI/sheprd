#![allow(clippy::unwrap_used)]
use super::*;
use crate::{
    browser::{Location, Shown, Store},
    menu::Page,
    sidebar::{ActivityPanel, layout_tests::full_draw},
    titlebar::tests::header_window,
};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn setup(cx: &mut TestAppContext) -> (gpui::Entity<SheprdWindow>, &mut VisualTestContext) {
    let fixture: sheprd_client::protocol::ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    let (view, cx) = cx.add_window_view(header_window);
    cx.update(|_, cx| {
        if cx.try_global::<Store>().is_none() {
            cx.set_global(Store::default());
        }
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.boot_id = fixture.boot_id.clone();
            let mut workspace = fixture.workspaces[0].clone();
            workspace.workspace_id = "w0".into();
            workspace.active_tab_id = "t0".into();
            workspace.focused = true;
            let mut tab = fixture.tabs[0].clone();
            tab.tab_id = "t0".into();
            tab.workspace_id = "w0".into();
            tab.focused = true;
            let mut pane = fixture.panes[0].clone();
            pane.pane_id = "p0".into();
            pane.workspace_id = "w0".into();
            pane.tab_id = "t0".into();
            pane.focused = true;
            snapshot.workspaces = vec![workspace];
            snapshot.tabs = vec![tab];
            snapshot.panes = vec![pane];
            snapshot.focused_workspace_id = Some("w0".into());
            snapshot.focused_tab_id = Some("t0".into());
            snapshot.focused_pane_id = Some("p0".into());
            let snapshot = std::sync::Arc::new(snapshot);
            view.live.snapshot = Some(snapshot.clone());
            view.endpoints[0].live.snapshot = Some(snapshot);
            view.config.sidebar_style.activity_bar = true;
            view.nav_history.clear();
            view.observe_nav_history(None, cx);
            cx.notify();
        });
    });
    cx.simulate_resize(size(px(1200.), px(600.)));
    draw(cx);
    (view, cx)
}

fn open_page_tab(
    view: &gpui::Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
    location: Location,
) -> TabId {
    let id = cx.update(|window, cx| {
        let (scope, workspace) = view.read(cx).browser_key().unwrap();
        let id = cx
            .global_mut::<Store>()
            .open(scope, &workspace, Some(location), None)
            .unwrap();
        view.update(cx, |view, cx| {
            view.show_browser_tab_in(None, id, window, cx);
        });
        id
    });
    draw(cx);
    id
}

fn shown_in_active_group(view: &gpui::Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Shown {
    view.read_with(cx, |view, cx| {
        let group = view.active_group().unwrap();
        view.group_shown(group, cx)
    })
}

#[gpui::test]
fn back_and_forward_walk_across_herdr_and_page_tabs(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);

    let tab1 = open_page_tab(&view, cx, Location::Devices);
    let tab2 = open_page_tab(&view, cx, Location::DemoJournal);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab2));

    // Back from tab2 -> tab1.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab1));

    // Back from tab1 -> original Herdr terminal tab (even though the Herdr
    // daemon never moved its focused_pane_id while page tabs were shown).
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);
    assert!(!view.read_with(cx, |view, cx| view.can_travel(Step::Back, cx)));

    // Forward -> tab1 -> tab2.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab1));
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab2));
    assert!(!view.read_with(cx, |view, cx| view.can_travel(Step::Forward, cx)));
}

#[gpui::test]
fn back_and_forward_mix_tabs_and_activity_bar_screens(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let devices_tab = open_page_tab(&view, cx, Location::Devices);

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
        });
    });
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Overview)
    );

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Usage, window, cx);
        });
    });
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Usage)
    );

    // Tooltip summary for Back names Overview.
    let summary = view
        .read_with(cx, |view, cx| view.next_travel_summary(Step::Back, cx))
        .unwrap();
    assert_eq!(
        summary.title,
        crate::sidebar::activity_label(ActivityPanel::Overview)
    );

    // Back: Usage -> Overview -> Devices tab -> Terminal.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Overview)
    );

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(view.read_with(cx, |view, _| view.activity_section()), None);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(devices_tab));

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);

    // Forward: Terminal -> Devices tab -> Overview -> Usage.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(devices_tab));

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Overview)
    );

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Usage)
    );
}

#[gpui::test]
fn skips_closed_tabs_without_losing_earlier_history(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let tab1 = open_page_tab(&view, cx, Location::Devices);
    let tab2 = open_page_tab(&view, cx, Location::DemoJournal);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab2));

    // Close tab1 from the store; Back from tab2 should skip it and land on Terminal.
    cx.update(|_, cx| {
        cx.global_mut::<Store>().close(tab1);
    });
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);
}

#[gpui::test]
fn right_click_on_back_opens_history_menu_and_jumps_multiple_steps(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let devices_tab = open_page_tab(&view, cx, Location::Devices);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            view.show_activity_panel(ActivityPanel::Usage, window, cx);
        });
    });
    draw(cx);

    let back = cx.debug_bounds("titlebar-back").unwrap();
    cx.simulate_mouse_down(back.center(), MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(back.center(), MouseButton::Right, Modifiers::default());
    draw(cx);

    assert_eq!(
        view.read_with(cx, |view, _| view.menu.page),
        Some(Page::NavigationHistory)
    );
    assert!(cx.debug_bounds("nav-history-menu").is_some());
    // Row 0 is Overview, Row 1 is Devices tab, Row 2 is Terminal.
    let item1 = cx.debug_bounds("nav-history-item-1").unwrap();
    cx.simulate_click(item1.center(), Modifiers::default());
    draw(cx);

    assert_eq!(view.read_with(cx, |view, _| view.menu.page), None);
    assert_eq!(view.read_with(cx, |view, _| view.activity_section()), None);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(devices_tab));
    assert!(view.read_with(cx, |view, cx| view.can_travel(Step::Back, cx)));
    assert!(view.read_with(cx, |view, cx| view.can_travel(Step::Forward, cx)));
}

#[gpui::test]
fn back_and_forward_walk_across_split_groups(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let left_tab = open_page_tab(&view, cx, Location::Devices);

    // Split into a second group and show a different page tab there.
    let (left, right, right_tab) = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.command(crate::controls::Command::SplitEditor, window, cx);
        });
        let slots = view.read(cx).group_slots();
        let (left, right) = (slots[0].id, slots[1].id);
        let (scope, workspace) = view.read(cx).browser_key().unwrap();
        let right_tab = cx
            .global_mut::<Store>()
            .open(scope, &workspace, Some(Location::DemoJournal), None)
            .unwrap();
        view.update(cx, |view, cx| {
            view.show_browser_tab_in(Some(right), right_tab, window, cx);
        });
        (left, right, right_tab)
    });
    draw(cx);

    assert_eq!(
        view.read_with(cx, |view, _| view.active_group()),
        Some(right)
    );
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(right_tab));

    // Back returns focus to the left group and its tab.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.active_group()),
        Some(left)
    );
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(left_tab));

    // Forward returns focus to the right group and its tab.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.active_group()),
        Some(right)
    );
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(right_tab));
}

#[gpui::test]
fn back_and_forward_walk_across_core_terminal_split_panes(cx: &mut TestAppContext) {
    use crate::controls::Command;
    use crate::core_terminals::tests::commands::{id, run, window_with_split};

    let (view, cx, tab) = window_with_split(cx, &["t1", "t2", "t3"]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_core_pane(tab, &id("t1"), window, cx);
        });
    });
    run(&view, cx, Command::FocusRight);
    run(&view, cx, Command::FocusRight);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t3")))
        );
    });

    // Back walks t3 -> t2 -> t1.
    run(&view, cx, Command::Back);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t2")))
        );
    });
    run(&view, cx, Command::Back);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t1")))
        );
    });

    // Forward walks t1 -> t2 -> t3.
    run(&view, cx, Command::Forward);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t2")))
        );
    });
    run(&view, cx, Command::Forward);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t3")))
        );
    });
}
