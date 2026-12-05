use super::*;
use crate::capacity::{Capacity, Layout, Range, Track, Verdict};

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

fn fill(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let devices = view.overview_devices();
            let range = view.devices_overview.capacity.view.range;
            view.devices_overview.capacity.rows =
                crate::devices_overview::prepare(&history(), &devices, range, NOW);
        })
    });
    draw(cx);
}

#[gpui::test]
fn the_capacity_panel_lists_each_sampled_device_with_its_verdict(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    open(&view, cx);
    let tab = cx.debug_bounds("devices-tab").unwrap();
    let panel = cx.debug_bounds("devices-capacity").unwrap();
    assert!(tab.contains(&panel.origin));
    // Nothing recorded: the panel says so and draws no rows.
    let empty = panel.size.height;

    fill(&view, cx);
    let rows = view.read_with(cx, |view, _| view.devices_overview.capacity.rows.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "local");
    assert_eq!(rows[0].series.cpu.len(), 30);
    assert_eq!(rows[0].judgement.verdict, Verdict::Upgrade);
    let filled = cx.debug_bounds("devices-capacity").unwrap();
    assert!(filled.size.height > empty, "the rows take room");
}

#[gpui::test]
fn the_switches_change_the_layout_and_range(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    open(&view, cx);
    fill(&view, cx);
    let table = cx.debug_bounds("devices-capacity").unwrap();
    for (selector, layout) in [
        ("devices-capacity-lines", Layout::Lines),
        ("devices-capacity-heatmap", Layout::Heatmap),
        ("devices-capacity-table", Layout::Table),
    ] {
        let switch = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(switch.center(), gpui::Modifiers::default());
        draw(cx);
        let shown = view.read_with(cx, |view, _| view.devices_overview.capacity.view.layout);
        assert_eq!(shown, layout);
        let panel = cx.debug_bounds("devices-capacity").unwrap();
        assert!(panel.size.height > 0.0.into(), "{selector} draws");
    }
    assert_eq!(
        cx.debug_bounds("devices-capacity").unwrap().size,
        table.size
    );

    let week = cx.debug_bounds("devices-capacity-range-7d").unwrap();
    cx.simulate_click(week.center(), gpui::Modifiers::default());
    let range = view.read_with(cx, |view, _| view.devices_overview.capacity.view.range);
    assert_eq!(range, Range::Week);
}
