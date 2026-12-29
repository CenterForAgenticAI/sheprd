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
use sheprd_client::link::ops::{Metrics, MetricsRange};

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
    assert!(cx.debug_bounds("usage-section-refresh").is_some());
    // Nothing recorded: the page says so and draws no rows.
    let empty = page.size.height;

    fill(&view, cx);
    let rows = view.read_with(cx, |view, _| view.machines.rows.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "local");
    assert_eq!(rows[0].series.cpu.len(), 30);
    assert_eq!(rows[0].judgement.unwrap().verdict, Verdict::Upgrade);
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

    // The short ranges leave the saved one, which older apps read.
    click(cx, "usage-machines-range-1h");
    let shown = view.read_with(cx, |view, _| view.machines.view);
    assert_eq!(shown.shown(), MetricsRange::Hour);
    assert_eq!(shown.range, Range::Week);
    click(cx, "usage-machines-range-30d");
    let shown = view.read_with(cx, |view, _| view.machines.view);
    assert_eq!((shown.range, shown.recent), (Range::Month, None));
}

/// The Devices overview's command, with the activity bar on.
fn devices(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.command(crate::controls::Command::DevicesOverview, window, cx);
        })
    });
    draw(cx);
}

fn overview_tabs(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        cx.try_global::<crate::browser::Store>()
            .map_or(0, |store| store.tabs().count())
    })
}

#[gpui::test]
fn the_devices_overview_opens_on_the_machines_page(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Workspaces, window, cx)
        });
    });
    draw(cx);
    assert!(!view.read_with(cx, |view, _| view.devices_overview_open()));

    devices(&view, cx);
    assert_eq!(overview_tabs(cx), 0, "no tab opens");
    let section = cx.debug_bounds("usage-section").unwrap();
    let table = cx.debug_bounds("devices-table").unwrap();
    let history = cx.debug_bounds("usage-machines").unwrap();
    assert!(section.contains(&table.origin));
    assert!(table.bottom() <= history.top(), "the history follows");
    assert!(view.read_with(cx, |view, _| view.devices_overview_open()));

    // Its other sections open in place, without the history.
    click(cx, "devices-section-network");
    assert!(cx.debug_bounds("devices-network").is_some());
    assert!(cx.debug_bounds("usage-machines").is_none());

    // Another page samples no device for this one, and comes back to it.
    click(cx, "usage-section-plans");
    assert!(!view.read_with(cx, |view, _| view.devices_overview_open()));
    devices(&view, cx);
    assert!(cx.debug_bounds("devices-network").is_some());
}

#[gpui::test]
fn an_agent_on_the_machines_page_opens_its_terminal(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let mut shown = crate::sidebar::layout_tests::snapshot(40);
            shown.focused_workspace_id = Some("w0".into());
            shown.focused_tab_id = Some("t0".into());
            view.live.snapshot = Some(std::sync::Arc::new(shown));
            view.live.status = crate::state::ConnectionStatus::Connected;
        })
    });
    devices(&view, cx);
    click(cx, "devices-row-local");
    click(cx, "devices-agent-local-p0");
    view.read_with(cx, |view, _| {
        assert_eq!(view.activity_section(), None, "the terminals show");
        assert_eq!(view.activity.return_to, Some(ActivityPanel::Usage));
    });
    assert!(cx.debug_bounds("usage-section").is_none());
}

/// Has this computer's service answer with two agents at work, one waiting.
fn answer(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let devices = view.overview_devices();
            let shown = view.machines.view;
            let (range, last) = (shown.shown(), 1000);
            let steps = range.steps();
            view.devices_overview.fleet.set(
                &devices[0],
                range,
                Ok(Metrics {
                    machine: "a".into(),
                    last_step: last,
                    cpu: vec![Some(12); steps],
                    memory: vec![Some(34); steps],
                    working: vec![Some(2); steps],
                    waiting: vec![Some(1); steps],
                    working_seconds: vec![Some(120); steps],
                    waiting_seconds: vec![Some(60); steps],
                }),
            );
            let fleet = &view.devices_overview.fleet;
            let (rows, totals, last) =
                super::super::machines::gather(&history(), fleet, &devices, shown, NOW, last);
            view.machines.rows = rows;
            view.machines.totals = totals;
            view.machines.last = last;
        })
    });
    draw(cx);
}

#[gpui::test]
fn the_hosts_own_history_replaces_the_apps_samples(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    devices(&view, cx);
    fill(&view, cx);
    assert!(cx.debug_bounds("usage-fleet").is_none(), "nobody answered");
    let row = view.read_with(cx, |view, _| view.machines.rows[0].clone());
    assert!(row.agents.is_none());

    answer(&view, cx);
    let chart = cx.debug_bounds("usage-fleet").unwrap();
    assert!(chart.bottom() <= cx.debug_bounds("devices-table").unwrap().top());
    let row = view.read_with(cx, |view, _| view.machines.rows[0].clone());
    assert_eq!(row.series.cpu, vec![Some(12); 30]);
    assert_eq!(row.agents.unwrap().peak(), 2);
    // The verdict still reads the app's 90 days.
    assert_eq!(row.judgement.unwrap().verdict, Verdict::Upgrade);

    // An hour has no app samples to fall back on.
    click(cx, "usage-machines-range-1h");
    fill(&view, cx);
    answer(&view, cx);
    let row = view.read_with(cx, |view, _| view.machines.rows[0].clone());
    assert_eq!(row.series.memory, vec![Some(34); 60]);
}

#[gpui::test]
fn a_machine_opens_its_full_charts(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    devices(&view, cx);
    answer(&view, cx);
    cx.simulate_resize(size(px(1200.), px(1600.)));
    draw(cx);
    assert!(cx.debug_bounds("usage-machines-charts-local").is_none());
    click(cx, "usage-machines-row-local");
    assert!(cx.debug_bounds("usage-machines-charts-local").is_some());
    click(cx, "usage-machines-row-local");
    assert!(cx.debug_bounds("usage-machines-charts-local").is_none());
}

#[gpui::test]
fn the_range_leaves_the_header_with_the_overview(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    devices(&view, cx);
    assert!(cx.debug_bounds("usage-machines-range-1h").is_some());
    click(cx, "devices-section-network");
    assert!(cx.debug_bounds("usage-machines-range-1h").is_none());
}

/// This app samples no load there, but its own service has a history.
#[cfg(feature = "sprites")]
#[gpui::test]
fn a_cloud_machine_has_a_row_without_a_verdict(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    devices(&view, cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let mut device = view.overview_devices().remove(0);
            device.id = "sprite".into();
            device.host = None;
            device.target = sheprd_client::ConnectTarget::Cloud {
                provider: sheprd_client::CloudProvider::Sprites,
                account: "lab".into(),
                id: "sprite".into(),
                machine: "sprite".into(),
                session: "default".into(),
            };
            let range = view.machines.view.range;
            view.machines.rows = super::super::machines::prepare(&history(), &[device], range, NOW);
            assert_eq!(view.machines.rows.len(), 1);
            assert!(view.machines.rows[0].judgement.is_none());
        })
    });
    draw(cx);
    assert!(cx.debug_bounds("usage-machines-row-sprite").is_some());
    for layout in ["usage-machines-lines", "usage-machines-heatmap"] {
        click(cx, layout);
    }
}

/// A service first run lately must not blank what this app sampled before.
#[gpui::test]
fn this_apps_samples_stay_from_before_a_service_first_ran(cx: &mut gpui::TestAppContext) {
    for range in [Range::Day, Range::Week, Range::Month, Range::Quarter] {
        let shown = crate::capacity::View {
            range,
            recent: None,
            ..Default::default()
        }
        .shown();
        assert_eq!(range.step() * 30, u64::from(shown.step()));
        assert_eq!(range.steps(), shown.steps() as u64);
    }

    let (view, cx) = usage(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let devices = view.overview_devices();
            let shown = crate::capacity::View {
                range: Range::Month,
                recent: None,
                ..view.machines.view
            };
            let (range, last) = (shown.shown(), (NOW / Range::Month.step()) as u32);
            let steps = range.steps();
            let mut cpu = vec![None; steps];
            cpu[steps - 1] = Some(12);
            let own = Metrics {
                machine: "a".into(),
                last_step: last,
                memory: cpu.clone(),
                cpu,
                working: vec![None; steps],
                waiting: vec![None; steps],
                working_seconds: vec![None; steps],
                waiting_seconds: vec![None; steps],
            };
            let fleet = &mut view.devices_overview.fleet;
            fleet.set(&devices[0], range, Ok(own));
            let (rows, ..) =
                super::super::machines::gather(&history(), fleet, &devices, shown, NOW, last);
            assert_eq!(rows[0].series.cpu[steps - 1], Some(12), "its own first");
            assert_eq!(rows[0].series.cpu[steps - 2], Some(40));
            assert_eq!(rows[0].series.memory[steps - 2], Some(98));
        })
    });
}
