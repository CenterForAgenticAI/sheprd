use super::*;
use crate::browser::{HerdrSpace, HerdrSpaces, HerdrTab, Scope, Store, herdr_app_id, is_herdr_app};
use sheprd_backend::{AgentStatus, RunState, TerminalId, TerminalInfo};
use sheprd_rex::{ProjectedSession, ProjectedTab};
use sheprd_session::panes::{Axis, Panes};
use std::{collections::BTreeMap, path::PathBuf};

fn block(session: &str, block: &str) -> TerminalInfo {
    TerminalInfo {
        agent: AgentStatus::Working,
        cwd: Some(PathBuf::from("/code/rex-demo")),
        foreground: None,
        id: TerminalId::new(format!("rex:{session}:{block}")).unwrap(),
        labels: BTreeMap::new(),
        name: None,
        reporter: Some("codex".into()),
        state: RunState::Running,
        title: Some("codex".into()),
    }
}

#[test]
fn projects_rex_sessions_into_store_without_disturbing_herdr_app() {
    let b1 = block("s1", "b1");
    let b2 = block("s1", "b2");
    let mut panes = Panes::single(b1.id.clone());
    panes.split(&b1.id, Axis::Row, b2.id.clone()).unwrap();

    let sessions = vec![ProjectedSession {
        session_id: "s1".into(),
        label: "demo-rex".into(),
        cwd: Some(PathBuf::from("/code/rex-demo")),
        tabs: vec![ProjectedTab {
            window_id: "w1".into(),
            title: Some("editor + agent".into()),
            panes: panes.clone(),
            blocks: vec![b1.clone(), b2.clone()],
        }],
    }];

    let (rex_spaces, blocks) = project_rex_sessions(&sessions);
    assert_eq!(blocks.len(), 2);
    assert_eq!(rex_spaces.spaces.len(), 1);
    assert!(is_herdr_app(&rex_spaces.spaces[0].id));

    let scope = Scope::endpoint("local:test");
    let mut store = Store::default();

    // Seed a Herdr desktop space first; mirroring Rex must leave it intact.
    let herdr_id = herdr_app_id("h1");
    let herdr_tab_id = herdr_app_id("ht1");
    let herdr_spaces = HerdrSpaces {
        spaces: vec![HerdrSpace {
            id: herdr_id.clone(),
            label: "Herdr".into(),
            custom: true,
            cwd: "/tmp".into(),
            tabs: vec![HerdrTab {
                id: herdr_tab_id.clone(),
                name: None,
                panes: Panes::single(TerminalId::new("t1").unwrap()),
            }],
        }],
        listed: [herdr_id.clone(), herdr_tab_id].into_iter().collect(),
    };
    assert!(store.mirror_herdr_app(&scope, &herdr_spaces));
    assert!(store.mirror_rex(&scope, &rex_spaces));

    // Both workspaces exist side by side, and Rex's split tree is preserved.
    assert!(store.kept_workspace(&scope, &herdr_id).is_some());
    let rex_ws_id = rex_space_id("s1");
    assert!(store.kept_workspace(&scope, &rex_ws_id).is_some());
    let rex_tabs: Vec<_> = store.in_workspace(&scope, &rex_ws_id).collect();
    assert_eq!(rex_tabs.len(), 1);
    assert!(matches!(
        &rex_tabs[0].location,
        Some(crate::browser::Location::CoreTerminal { panes: p, .. }) if *p == panes
    ));

    // Clearing Rex leaves Herdr desktop space untouched.
    assert!(store.mirror_rex(&scope, &HerdrSpaces::default()));
    assert!(store.kept_workspace(&scope, &rex_ws_id).is_none());
    assert!(store.kept_workspace(&scope, &herdr_id).is_some());
}

#[test]
fn shared_rex_mirror_syncs_inventory_to_every_window() {
    let mut mirror = RexMirror::default();
    let mut window_a = crate::core_terminals::infos::Infos::default();
    let mut window_b = crate::core_terminals::infos::Infos::default();

    let mut b1 = block("s1", "b1");
    b1.agent = AgentStatus::Working;
    let now = Instant::now();
    mirror.set_blocks(now, vec![b1.clone()]);

    // Both windows sync from the same global snapshot without losing updates.
    assert!(mirror.sync_into(&mut window_a));
    assert!(mirror.sync_into(&mut window_b));
    assert!(!mirror.sync_into(&mut window_a));
    assert_eq!(
        window_a.get(&b1.id).map(|i| i.agent),
        Some(AgentStatus::Working)
    );
    assert_eq!(
        window_b.get(&b1.id).map(|i| i.agent),
        Some(AgentStatus::Working)
    );

    // A status update propagates to both windows.
    b1.agent = AgentStatus::Done;
    mirror.set_blocks(now, vec![b1.clone()]);
    assert!(mirror.sync_into(&mut window_a));
    assert!(mirror.sync_into(&mut window_b));
    assert_eq!(
        window_a.get(&b1.id).map(|i| i.agent),
        Some(AgentStatus::Done)
    );
    assert_eq!(
        window_b.get(&b1.id).map(|i| i.agent),
        Some(AgentStatus::Done)
    );

    // Clearing removes Rex availability and entries from both windows.
    mirror.clear_blocks();
    assert!(mirror.sync_into(&mut window_a));
    assert!(mirror.sync_into(&mut window_b));
    assert!(!window_a.rex_available());
    assert!(!window_b.rex_available());
    assert!(window_a.get(&b1.id).is_none());
    assert!(window_b.get(&b1.id).is_none());
}
