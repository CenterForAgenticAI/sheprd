use super::*;
use sheprd_chat_protocol::{
    RailBadge, RailComponent, RailPanel, RailProgress, RailSource, RailTone, WorktreeRailPanel,
    worktree_rail::upsert_in,
};
use std::time::Duration;
use tempfile::TempDir;

fn sample_worktree_panel(id: &str, title: &str, source: RailSource) -> WorktreeRailPanel {
    WorktreeRailPanel {
        panel: RailPanel {
            id: id.to_owned(),
            title: title.to_owned(),
            icon: None,
            badge: Some(RailBadge {
                text: "2 findings".to_owned(),
                tone: RailTone::Warning,
            }),
            pinned: false,
            below_header: Some(RailProgress {
                label: Some("Scanning".to_owned()),
                value: Some(1),
                max: 2,
                tone: RailTone::Accent,
                ..RailProgress::default()
            }),
            body: vec![RailComponent::Text {
                text: "Shared finding".to_owned(),
                tone: RailTone::Normal,
                bold: false,
                mono: false,
            }],
        },
        source,
        owner: Some("security-check".to_owned()),
        run_id: Some(7),
        updated_at: Some(1_700_000_000),
    }
}

#[test]
fn sibling_chats_in_same_worktree_share_panels_and_see_automation_updates() {
    let dir = TempDir::new().unwrap();
    let store_dir = dir.path().join("rail-store");
    let wt = dir.path().join("worktree-a");
    let nested = wt.join("crates").join("app");
    std::fs::create_dir_all(wt.join(".git")).unwrap();
    std::fs::create_dir_all(&nested).unwrap();

    // Automation publishes a progress panel before either chat opens.
    let progress =
        sample_worktree_panel("automation-run-7", "Security Check", RailSource::Automation);
    let wt_root = sheprd_chat_protocol::worktree_rail::resolve_worktree_root(&wt);
    upsert_in(&store_dir, &wt_root, &progress).unwrap();

    // Tab A runs in the worktree root; Tab B runs in a subdirectory of the same worktree.
    let mut cfg_a = config();
    cfg_a.cwd = wt.clone();
    let mut tab_a = harness_with(cfg_a);
    tab_a.session.keep_worktree_rail(store_dir.clone());

    let mut cfg_b = config();
    cfg_b.cwd = nested;
    let mut tab_b = harness_with(cfg_b);
    tab_b.session.keep_worktree_rail(store_dir.clone());

    // Both tabs immediately see the automation panel on load.
    assert_eq!(tab_a.session.transcript().worktree_rail_panels.len(), 1);
    assert_eq!(tab_b.session.transcript().worktree_rail_panels.len(), 1);
    assert_eq!(
        tab_a.session.transcript().worktree_rail_panels[0].panel.id,
        "automation-run-7"
    );

    // Tab B's security-check agent upserts a worktree-scoped findings panel.
    let findings =
        sample_worktree_panel("security-findings", "Security Findings", RailSource::Agent);
    let (tx_b, rx_b) = bounded(16);
    tab_b.session.handle(Input::Attach(Attach {
        conn: ConnId(1),
        local: false,
        outbox: tx_b,
        since: None,
    }));
    let cmd_id = CommandId::random();
    tab_b.session.handle(Input::Command {
        command: Command::UpsertWorktreeRailPanel {
            panel: Box::new(findings),
        },
        conn: ConnId(1),
        id: cmd_id,
    });
    // Tab B updates synchronously.
    assert_eq!(tab_b.session.transcript().worktree_rail_panels.len(), 2);
    let acked = rx_b.try_iter().any(|msg| {
        matches!(
            msg,
            ServerMessage::Ack {
                id,
                rejected: None
            } if id == cmd_id
        )
    });
    assert!(acked);

    // Tab A picks up Tab B's findings on its next watcher tick.
    let due = tab_a.session.next_tick().expect("poll scheduled") + Duration::from_millis(1);
    tab_a.session.tick(due);
    let ids_a: Vec<&str> = tab_a
        .session
        .transcript()
        .worktree_rail_panels
        .iter()
        .map(|p| p.panel.id.as_str())
        .collect();
    assert_eq!(ids_a, vec!["automation-run-7", "security-findings"]);

    // Removing the automation panel propagates to Tab A as well.
    let remove_id = CommandId::random();
    tab_b.session.handle(Input::Command {
        command: Command::RemoveWorktreeRailPanel {
            id: "automation-run-7".to_owned(),
        },
        conn: ConnId(1),
        id: remove_id,
    });
    assert_eq!(tab_b.session.transcript().worktree_rail_panels.len(), 1);
    let due2 = tab_a.session.next_tick().expect("poll scheduled") + Duration::from_millis(1);
    tab_a.session.tick(due2);
    assert_eq!(tab_a.session.transcript().worktree_rail_panels.len(), 1);
    assert_eq!(
        tab_a.session.transcript().worktree_rail_panels[0].panel.id,
        "security-findings"
    );
}
