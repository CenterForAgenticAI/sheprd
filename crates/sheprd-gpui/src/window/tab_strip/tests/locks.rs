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
