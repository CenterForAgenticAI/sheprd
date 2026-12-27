//! The exporter over a window's own state, through its switch.
use super::{
    super::{EVERY, Exporter, configure},
    serving::{SCRAPE, ask, free_port},
};
use crate::{
    sidebar::layout_tests::{fixture_window, snapshot},
    state::ConnectionStatus,
};
use std::sync::Arc;

#[gpui::test]
fn the_switch_opens_and_closes_the_port(cx: &mut gpui::TestAppContext) {
    let port = free_port();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.live.snapshot = Some(Arc::new(snapshot(40)));
        view.live.status = ConnectionStatus::Connected;
        view
    });
    let count = |text: &str, series: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(series));
        line.unwrap_or_else(|| panic!("no {series} in {text}"))
            .trim()
            .parse::<usize>()
            .unwrap()
    };
    cx.update(|_, cx| configure(cx, None));
    assert!(!cx.update(|_, cx| cx.has_global::<Exporter>()));

    cx.update(|_, cx| configure(cx, Some(port)));
    cx.run_until_parked();
    let text = ask(port, SCRAPE);
    let shown = snapshot(40);
    assert_eq!(count(&text, "sheprd_windows"), 1);
    assert_eq!(
        count(
            &text,
            "sheprd_workspaces{location=\"local\",backend=\"herdr1\"}"
        ),
        shown.workspaces.len()
    );
    assert_eq!(
        count(&text, "sheprd_tabs{location=\"local\",backend=\"herdr1\"}"),
        shown.tabs.len()
    );
    let agents: usize = (text.lines())
        .filter(|line| line.starts_with("sheprd_agents{location=\"local\""))
        .filter_map(|line| line.rsplit(' ').next()?.parse::<usize>().ok())
        .sum();
    assert_eq!(agents, shown.agents.len());
    for workspace in &shown.workspaces {
        assert!(
            !text.contains(&format!("\"{}\"", workspace.label)),
            "names a workspace"
        );
    }

    // With its last window closed the app may run on, for Settings: the
    // window counts for nothing, and the switch still works.
    drop(view);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    cx.executor().advance_clock(EVERY);
    cx.run_until_parked();
    let text = ask(port, SCRAPE);
    assert_eq!(count(&text, "sheprd_windows"), 0);
    assert_eq!(
        count(
            &text,
            "sheprd_workspaces{location=\"local\",backend=\"herdr1\"}"
        ),
        0
    );
    cx.cx.update(|cx| {
        configure(cx, None);
        assert!(!cx.has_global::<Exporter>());
    });
}
