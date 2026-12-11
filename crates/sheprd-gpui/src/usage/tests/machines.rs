//! The Usage section's Machines page against a headless window.
use crate::{
    SheprdWindow,
    capacity::{Capacity, Layout, Page, Range, Track, Verdict},
    sidebar::{
        ActivityPanel,
        layout_tests::{SidebarFixture, fixture_window, full_draw},
    },
};
use gpui::{AppContext as _, Entity, Modifiers, VisualTestContext, px, size};

const NOW: u64 = 1_000_000;

/// A month of busy days on this computer, memory climbing to full.
fn history() -> Capacity {
    let mut track = Track::default();
    for day in 0..30u64 {
        let memory = 70. + day as f32;
        track.record(NOW - (29 - day) * 48, Some(40.), Some(memory.min(100.)));
    }
    Capacity::for_test([("local".to_owned(), track)])
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        full_draw(window, cx).clear(cx);
    });
}

/// The Usage section, on its Plans page.
fn usage(cx: &mut gpui::TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.config.sidebar_style.activity_bar = true;
            view.config.usage.show = true;
            view.machines.view.page = Page::Plans;
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(1200.), px(800.)));
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Usage, window, cx)
        });
    });
    draw(cx);
    (view, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    draw(cx);
}

fn fill(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let devices = view.overview_devices();
            let range = view.machines.view.range;
            view.machines.rows = super::super::machines::prepare(&history(), &devices, range, NOW);
        })
    });
    draw(cx);
}

#[gpui::test]
fn machines_is_a_page_of_the_usage_section(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    // Limits first, as the fixture chose.
    assert!(cx.debug_bounds("usage-section-host-0").is_some());
    assert!(cx.debug_bounds("usage-machines").is_none());

    click(cx, "usage-section-machines");
    assert_eq!(
        view.read_with(cx, |view, _| view.machines.view.page),
        Page::Machines
    );
    let section = cx.debug_bounds("usage-section").unwrap();
    let page = cx.debug_bounds("usage-machines").unwrap();
    assert!(section.contains(&page.origin));
    assert!(cx.debug_bounds("usage-section-host-0").is_none());
    assert!(cx.debug_bounds("usage-section-refresh").is_none());
    // Nothing recorded: the page says so and draws no rows.
    let empty = page.size.height;

    fill(&view, cx);
    let rows = view.read_with(cx, |view, _| view.machines.rows.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "local");
    assert_eq!(rows[0].series.cpu.len(), 30);
    assert_eq!(rows[0].judgement.verdict, Verdict::Upgrade);
    let filled = cx.debug_bounds("usage-machines").unwrap();
    assert!(filled.size.height > empty, "the rows take room");

    click(cx, "usage-section-plans");
    assert!(cx.debug_bounds("usage-machines").is_none());
    assert!(cx.debug_bounds("usage-section-host-0").is_some());
}

#[gpui::test]
fn the_switches_change_the_layout_and_range(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    click(cx, "usage-section-machines");
    fill(&view, cx);
    let table = cx.debug_bounds("usage-machines").unwrap();
    for (selector, layout) in [
        ("usage-machines-lines", Layout::Lines),
        ("usage-machines-heatmap", Layout::Heatmap),
        ("usage-machines-table", Layout::Table),
    ] {
        click(cx, selector);
        let shown = view.read_with(cx, |view, _| view.machines.view.layout);
        assert_eq!(shown, layout);
        assert!(
            cx.debug_bounds("usage-machines").is_some(),
            "{selector} draws"
        );
    }
    assert_eq!(cx.debug_bounds("usage-machines").unwrap().size, table.size);

    click(cx, "usage-machines-range-7d");
    let shown = view.read_with(cx, |view, _| view.machines.view);
    assert_eq!(shown.range, Range::Week);
    assert_eq!(shown.page, Page::Machines);
}
