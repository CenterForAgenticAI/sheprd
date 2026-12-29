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
        caps: ClientCaps::default(),
        conn: ConnId(1),
        delta: false,
        local: false,
        outbox: tx_b.into(),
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

#[test]
fn worktree_rail_change_size_counts_panel_payload_bytes() {
    let body_text = "x".repeat(8 * 1024);
    let panel = WorktreeRailPanel {
        panel: RailPanel {
            id: "findings".into(),
            title: "Findings".into(),
            icon: None,
            badge: None,
            pinned: false,
            below_header: None,
            body: vec![RailComponent::Text {
                text: body_text.clone(),
                tone: RailTone::Normal,
                bold: false,
                mono: false,
            }],
        },
        source: RailSource::Agent,
        owner: Some("security-audit".into()),
        run_id: None,
        updated_at: Some(1),
    };
    let size = change_size(&Change::WorktreeRailPanels {
        panels: vec![panel],
    });
    assert!(
        size >= body_text.len(),
        "expected change_size ({size}) to account for panel payload ({})",
        body_text.len()
    );
}

#[test]
fn worktree_rail_panels_survive_agent_switch() {
    let dir = TempDir::new().unwrap();
    let wt = dir.path().join("wt");
    std::fs::create_dir_all(wt.join(".git")).unwrap();
    let store_dir = dir.path().join("worktree-rail");

    let findings =
        sample_worktree_panel("security-findings", "Security Findings", RailSource::Agent);
    let wt_root = sheprd_chat_protocol::worktree_rail::resolve_worktree_root(&wt);
    upsert_in(&store_dir, &wt_root, &findings).unwrap();

    let mut cfg = config();
    cfg.cwd = wt;
    cfg.agent = "Gemini".into();
    cfg.choices = Some(vec![Agent::Claude, Agent::Gemini]);
    cfg.harness = Some(Agent::Gemini);
    let mut harness = harness_with(cfg);
    harness.session.keep_worktree_rail(store_dir);
    harness.session.start();
    let init = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init, json!({"protocolVersion": 1, "agentCapabilities": {}}));
    let new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(new, json!({"sessionId": "g1"}));
    assert_eq!(harness.session.transcript().worktree_rail_panels.len(), 1);

    let (tx, rx) = bounded(16);
    harness.session.handle(Input::Attach(Attach {
        caps: ClientCaps::default(),
        conn: ConnId(1),
        delta: false,
        local: false,
        outbox: tx.into(),
        since: None,
    }));
    let _ = rx.try_iter().count();

    let cmd_id = CommandId::random();
    harness.session.handle(Input::Command {
        command: Command::SwitchAgent {
            agent: Agent::Claude,
            model: None,
            when_idle: false,
        },
        conn: ConnId(1),
        id: cmd_id,
    });

    assert_eq!(harness.session.transcript().worktree_rail_panels.len(), 1);
    assert_eq!(
        harness.session.transcript().worktree_rail_panels[0]
            .panel
            .id,
        "security-findings"
    );
    let snapshot_kept = rx.try_iter().any(|msg| match msg {
        ServerMessage::Snapshot { transcript, .. } => {
            transcript.worktree_rail_panels.len() == 1
                && transcript.worktree_rail_panels[0].panel.id == "security-findings"
        }
        _ => false,
    });
    assert!(
        snapshot_kept,
        "replacement Snapshot after agent switch must preserve worktree_rail_panels"
    );
}
