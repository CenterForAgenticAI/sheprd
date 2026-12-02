#![allow(clippy::unwrap_used)]

use super::super::{
    engine::{ClaimOutcome, ClaimRequest, LockTable, OwnerKey, OwnerMeta},
    path::NormalizedPath,
};
use crate::control::protocol::locks::LockProvenance;
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn pane_owner(pane: &str) -> OwnerKey {
    OwnerKey {
        daemon: Some("/tmp/herdr.sock".into()),
        pane: Some(pane.into()),
        terminal: None,
    }
}

fn core_owner(terminal: &str) -> OwnerKey {
    OwnerKey {
        daemon: None,
        pane: None,
        terminal: Some(terminal.into()),
    }
}

fn meta(label: &str) -> OwnerMeta {
    OwnerMeta {
        label: Some(label.into()),
        agent_status: Some("working".into()),
        blocked: false,
    }
}

fn path(p: &str) -> NormalizedPath {
    NormalizedPath::from_resolved(Path::new(p))
}

#[test]
fn tab_summary_reports_held_and_waiting_for_herdr_and_core_tabs() {
    let mut table = LockTable::default();
    let now = Instant::now();

    assert!(matches!(
        table.try_claim(
            ClaimRequest {
                endpoint: "local".into(),
                owner: pane_owner("w_1:p1"),
                owner_meta: meta("Claude"),
                paths: vec![path("/repo/src/a.rs")],
                provenance: LockProvenance::Manual,
                reason: Some("refactor".into()),
                ttl: Duration::from_secs(300),
                waiter_sequence: None,
            },
            now
        ),
        ClaimOutcome::Granted(_)
    ));
    assert!(table.take_ui_changed());
    assert!(!table.take_ui_changed());

    let (_guard, _) = table
        .register_waiter(
            "local",
            core_owner("t7"),
            meta("Codex"),
            vec![path("/repo/src/a.rs")],
            now,
        )
        .unwrap();
    assert!(table.take_ui_changed());

    let p1 = table.tab_summary(Some("/tmp/herdr.sock"), &["w_1:p1"], &[], now);
    assert_eq!(p1.held.len(), 1);
    assert!(!p1.is_waiting());

    // Another local daemon with the same pane ID must not inherit p1's locks.
    assert!(
        table
            .tab_summary(Some("/tmp/other.sock"), &["w_1:p1"], &[], now)
            .is_empty()
    );

    let t7 = table.tab_summary(None, &[], &["t7"], now);
    assert!(t7.held.is_empty());
    assert!(t7.is_waiting());
    assert_eq!(t7.waiting[0].blocked_by.len(), 1);

    let expected_path = path("/repo/src/a.rs");
    let blockers = table.locks_blocking_tab(None, &[], &["t7"], now);
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].path, expected_path.as_str());

    // Direct UI force-unlock clears the blocker and bumps the UI revision.
    assert!(table.force_unlock_entry("local", expected_path.as_str(), now));
    assert!(table.take_ui_changed());
    assert!(
        table
            .tab_summary(Some("/tmp/herdr.sock"), &["w_1:p1"], &[], now)
            .is_empty()
    );
    assert!(table.locks_blocking_tab(None, &[], &["t7"], now).is_empty());
}
