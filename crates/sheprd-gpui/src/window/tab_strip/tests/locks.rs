#![allow(clippy::unwrap_used)]

use super::*;
use crate::{
    config::TabLayoutMode,
    control::{
        protocol::locks::LockProvenance,
        server::locks::{
            engine::{ClaimOutcome, ClaimRequest, LockTable, OwnerKey, OwnerMeta},
            path::NormalizedPath,
        },
    },
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn redraw(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        view.update(cx, |view, _| view.settle_tabs());
    }
}

#[gpui::test]
fn tab_holding_lock_shows_badge_opens_inspector_and_force_unlocks(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Classic);
    cx.update(|_, cx| cx.set_global(LockTable::default()));
    redraw(&view, cx);

    let (tab_id, pane_id) = view.read_with(cx, |v, _| {
        let snapshot = v.live.snapshot.as_ref().unwrap();
        let tab = snapshot
            .tabs
            .iter()
            .find(|t| t.workspace_id == "w1")
            .unwrap();
        let pane = snapshot
            .panes
            .iter()
            .find(|p| p.tab_id == tab.tab_id)
            .unwrap();
        (tab.tab_id.clone(), pane.pane_id.clone())
    });

    let selector: &'static str = Box::leak(format!("tab-lock-{tab_id}").into_boxed_str());
    assert!(
        cx.debug_bounds(selector).is_none(),
        "unlocked tab must not draw a lock badge"
    );

    // Claim a file lock for the tab's pane.
    cx.update(|_, cx| {
        let now = Instant::now();
        let outcome = cx.default_global::<LockTable>().try_claim(
            ClaimRequest {
                endpoint: "local".into(),
                owner: OwnerKey {
                    daemon: None,
                    pane: Some(pane_id.clone()),
                    terminal: None,
                },
                owner_meta: OwnerMeta {
                    label: Some("Claude".into()),
                    agent_status: Some("working".into()),
                    blocked: false,
                },
                paths: vec![NormalizedPath::from_resolved(Path::new("/repo/src/lib.rs"))],
                provenance: LockProvenance::Manual,
                reason: Some("refactor".into()),
                ttl: Duration::from_secs(300),
                waiter_sequence: None,
            },
            now,
        );
        assert!(matches!(outcome, ClaimOutcome::Granted(_)));
    });
    view.update(cx, |_, cx| cx.notify());
    redraw(&view, cx);

    let badge_bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("locked tab must draw its lock badge"));

    // Clicking the badge opens the LockInspect popover.
    cx.simulate_click(badge_bounds.center(), Modifiers::default());
    redraw(&view, cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.menu.page),
        Some(crate::menu::Page::LockInspect)
    );

    // Clicking the one-click Force unlock button breaks the lock and closes the popover.
    let unlock_bounds = cx
        .debug_bounds("lock-inspect-unlock-0")
        .unwrap_or_else(|| panic!("LockInspect popover must draw a Force unlock button"));
    cx.simulate_click(unlock_bounds.center(), Modifiers::default());
    redraw(&view, cx);

    assert_eq!(view.read_with(cx, |v, _| v.menu.page), None);
    assert!(
        cx.debug_bounds(selector).is_none(),
        "badge must disappear after force unlock"
    );
}

#[gpui::test]
fn inactive_compact_tab_draws_lock_badge_and_matches_measured_width(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Compact);
    cx.update(|_, cx| cx.set_global(LockTable::default()));

    // Attach a pane to the inactive `plain` tab so we can lock a background tab.
    let (inactive_tab_id, inactive_pane_id) = view.update(cx, |v, _| {
        let mut snapshot = (**v.live.snapshot.as_ref().unwrap()).clone();
        let tab = snapshot
            .tabs
            .iter()
            .find(|t| t.tab_id == "plain")
            .unwrap()
            .clone();
        assert!(!tab.focused, "plain tab must be inactive");
        let mut pane = snapshot.panes[0].clone();
        pane.pane_id = "w1:p_plain".into();
        pane.tab_id = tab.tab_id.clone();
        snapshot.panes.push(pane);
        v.live.snapshot = Some(Arc::new(snapshot));
        (tab.tab_id, "w1:p_plain".to_owned())
    });

    cx.update(|_, cx| {
        let outcome = cx.default_global::<LockTable>().try_claim(
            ClaimRequest {
                endpoint: "local".into(),
                owner: OwnerKey {
                    daemon: None,
                    pane: Some(inactive_pane_id.clone()),
                    terminal: None,
                },
                owner_meta: OwnerMeta {
                    label: Some("Background Agent".into()),
                    agent_status: Some("working".into()),
                    blocked: false,
                },
                paths: vec![NormalizedPath::from_resolved(Path::new("/repo/src/bg.rs"))],
                provenance: LockProvenance::Manual,
                reason: Some("background edit".into()),
                ttl: Duration::from_secs(300),
                waiter_sequence: None,
            },
            Instant::now(),
        );
        assert!(matches!(outcome, ClaimOutcome::Granted(_)));
    });
    view.update(cx, |_, cx| cx.notify());
    redraw(&view, cx);

    let badge_selector: &'static str =
        Box::leak(format!("tab-lock-{inactive_tab_id}").into_boxed_str());
    let tab_selector: &'static str = Box::leak(format!("tab-{inactive_tab_id}").into_boxed_str());

    let badge = cx
        .debug_bounds(badge_selector)
        .unwrap_or_else(|| panic!("inactive compact tab must draw its lock badge"));
    let tab_bounds = cx
        .debug_bounds(tab_selector)
        .unwrap_or_else(|| panic!("inactive compact tab must exist"));
    assert!(
        badge.left() >= tab_bounds.left() && badge.right() <= tab_bounds.right(),
        "badge {badge:?} must fit inside inactive compact tab {tab_bounds:?}"
    );

    let measured_width = cx.update(|window, cx| {
        let view = view.read(cx);
        let indicators = Indicators::new(
            None,
            crate::config::StatusIcons::default(),
            false,
            false,
            &view.theme,
        );
        let snapshot = view.live.snapshot.as_ref().unwrap();
        let tab = snapshot
            .tabs
            .iter()
            .find(|t| t.tab_id == inactive_tab_id)
            .unwrap();
        let shape = TabShape {
            lead: herdr_mark(snapshot, tab).lead(),
            role: false,
            zoomed: tab.zoomed,
            muted: false,
            locked: true,
            selected: false,
        };
        let label = SharedString::from(tab.label.clone());
        view.tab_width(&label, shape, indicators, window)
    });
    assert!(
        (tab_bounds.size.width - px(measured_width)).abs() <= px(0.5),
        "inactive locked compact tab drew {:?}, measured {measured_width}",
        tab_bounds.size.width
    );

    // Clicking the inactive tab's lock badge opens the inspector and allows force-unlock.
    cx.simulate_click(badge.center(), Modifiers::default());
    redraw(&view, cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.menu.page),
        Some(crate::menu::Page::LockInspect)
    );
}
