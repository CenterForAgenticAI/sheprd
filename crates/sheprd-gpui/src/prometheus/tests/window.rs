//! The exporter over a window's own state, through its switch.
use super::{
    super::Exporter,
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
        view.config.prometheus.port = port;
        view
    });
    view.update(cx, |view, cx| view.poll_prometheus(cx));
    assert!(
        !cx.update(|_, cx| cx.has_global::<Exporter>()),
        "off by default: nothing is counted and no port opens"
    );

    view.update(cx, |view, cx| {
        view.config.features.prometheus = true;
        view.poll_prometheus(cx);
    });
    let text = ask(port, SCRAPE);
    let count = |series: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(series));
        line.unwrap_or_else(|| panic!("no {series} in {text}"))
            .trim()
            .parse::<usize>()
            .unwrap()
    };
    let shown = snapshot(40);
    assert_eq!(count("sheprd_windows"), 1);
    assert_eq!(
        count("sheprd_workspaces{location=\"local\",backend=\"herdr1\"}"),
        shown.workspaces.len()
    );
    assert_eq!(
        count("sheprd_tabs{location=\"local\",backend=\"herdr1\"}"),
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

    view.update(cx, |view, cx| {
        view.config.features.prometheus = false;
        view.poll_prometheus(cx);
    });
    assert!(cx.update(|_, cx| cx.global::<Exporter>().server.is_none()));
}
