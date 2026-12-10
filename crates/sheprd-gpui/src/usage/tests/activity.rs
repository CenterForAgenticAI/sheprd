//! The Usage section's Cost and Tokens pages against a headless window,
//! drawn from a summary set directly, as a read of the index leaves it.
use crate::{
    SheprdWindow,
    capacity::Page,
    sidebar::{
        ActivityPanel,
        layout_tests::{SidebarFixture, fixture_window, full_draw},
    },
};
use gpui::{AppContext as _, Entity, Modifiers, VisualTestContext, px, size};
use sheprd_traces::usage::{
    Tokens,
    price::Cost,
    summary::{AgentPoint, Machine, Query, Range, Share, Summary, TopSession},
};
use std::sync::Arc;

const NOW: i64 = 1_794_916_800_000;

fn share(key: &str, agent: Option<&str>, tokens: i64, cost: f64) -> Share {
    Share {
        key: key.into(),
        label: key.into(),
        agent: agent.map(Into::into),
        tokens,
        cost,
        priced: true,
    }
}

fn summary() -> Summary {
    let query = Query::ending(Range::Month, NOW, 0, None);
    let mut summary = Summary::empty(&query);
    let totals = &mut summary.totals;
    totals.tokens = Tokens {
        input: 1_000,
        cache_write_5m: 2_000,
        cache_write_1h: 0,
        cache_read: 90_000,
        output: 7_000,
        reasoning: 1_000,
    };
    totals.processed = 100_000;
    totals.cost = Cost {
        input: 1.,
        cache_write: 2.,
        cache_read: 3.,
        output: 4.,
    };
    totals.cache_savings = 50.;
    totals.sessions = 3;
    totals.active = 2;
    summary.previous.processed = 50_000;
    summary.previous.cost.output = 5.;
    for (index, point) in summary.series.iter_mut().enumerate().skip(28) {
        point.agents.push(AgentPoint {
            agent: "claude".into(),
            tokens: 40_000 + index as i64,
            cost: 4.,
        });
    }
    summary.agents = vec![
        share("claude", None, 90_000, 9.),
        share("codex", None, 10_000, 1.),
    ];
    summary.models = vec![share("claude-opus-5-5", Some("claude"), 90_000, 9.)];
    summary.hosts = vec![share("host-a", None, 100_000, 10.)];
    summary.projects = vec![share("app", None, 100_000, 10.)];
    summary.machines = vec![
        Machine {
            id: "host-a".into(),
            label: "studio".into(),
        },
        Machine {
            id: "host-b".into(),
            label: "m4-pro-1".into(),
        },
    ];
    summary.sessions = vec![TopSession {
        id: "s1".into(),
        title: Some("Fix login".into()),
        agent: "claude".into(),
        host: "studio".into(),
        project: Some("app".into()),
        started_at: None,
        updated_at: None,
        tokens: 60_000,
        cost: 6.,
    }];
    summary
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        full_draw(window, cx).clear(cx);
    });
}

fn usage(cx: &mut gpui::TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.config.sidebar_style.activity_bar = true;
            view.machines.view.page = Page::Cost;
            view.usage_activity.summary = Some(Arc::new(summary()));
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(1200.), px(1400.)));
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

#[gpui::test]
fn cost_is_the_first_page_with_every_card(cx: &mut gpui::TestAppContext) {
    let (_, cx) = usage(cx);
    let section = cx.debug_bounds("usage-section").unwrap();
    for card in [
        "usage-activity-headline",
        "usage-activity-agents",
        "usage-activity-chart",
        "usage-activity-totals",
        "usage-activity-cost",
        "usage-activity-models",
        "usage-activity-machines",
        "usage-activity-projects",
        "usage-activity-sessions",
    ] {
        let bounds = cx.debug_bounds(card).unwrap_or_else(|| panic!("{card}"));
        assert!(
            section.contains(&bounds.origin),
            "{card} inside the section"
        );
    }
    // The chart sits beside the headline, not below it.
    let headline = cx.debug_bounds("usage-activity-headline").unwrap();
    let chart = cx.debug_bounds("usage-activity-chart").unwrap();
    assert!(chart.left() > headline.right());
    assert!(cx.debug_bounds("usage-activity-empty").is_none());
    assert!(cx.debug_bounds("usage-section-host-0").is_none());
}

#[gpui::test]
fn the_pickers_change_the_metric_span_and_machine(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    click(cx, "usage-section-tokens");
    assert_eq!(
        view.read_with(cx, |view, _| view.machines.view.page),
        Page::Tokens
    );
    assert!(cx.debug_bounds("usage-activity-headline").is_some());

    click(cx, "usage-activity-range-7d");
    assert_eq!(
        view.read_with(cx, |view, _| view.machines.view.span),
        Range::Week
    );

    click(cx, "usage-activity-host-1");
    assert_eq!(
        view.read_with(cx, |view, _| view.usage_activity.host.clone()),
        Some("host-b".into())
    );
    // One machine chosen: its projects take the machines' place.
    assert!(cx.debug_bounds("usage-activity-machines").is_none());
    assert!(cx.debug_bounds("usage-activity-projects").is_some());
    click(cx, "usage-activity-host-all");
    assert_eq!(
        view.read_with(cx, |view, _| view.usage_activity.host.clone()),
        None
    );

    click(cx, "usage-section-plans");
    assert!(cx.debug_bounds("usage-activity").is_none());
}

#[gpui::test]
fn an_empty_span_says_where_usage_comes_from(cx: &mut gpui::TestAppContext) {
    let (view, cx) = usage(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let query = Query::ending(Range::Month, NOW, 0, None);
            view.usage_activity.summary = Some(Arc::new(Summary::empty(&query)));
        })
    });
    draw(cx);
    assert!(cx.debug_bounds("usage-activity-empty").is_some());
    assert!(cx.debug_bounds("usage-activity-chart").is_some());
}
