use crate::{
    LABEL_BLOCK, LABEL_FLAVOR, LABEL_SESSION, LABEL_WINDOW, RexAddress, TreeEvent, TreeState,
    project_sessions,
    wire::{
        ControlFrame, RexBlock, RexBlockStatus, RexLayoutNode, RexSession, RexSplitDirection,
        RexWindow,
    },
};
use serde_json::json;
use sheprd_backend::{AgentStatus, Change, Exit, ProgramState, RunState};
use sheprd_session::panes::{Axis, Node, Share};
use std::path::PathBuf;

fn sample_session() -> RexSession {
    RexSession {
        id: "session:abc".into(),
        label: Some("sheprd-dev".into()),
        cwd: None,
        blocks: Vec::new(),
        windows: vec![RexWindow {
            id: "win-1".into(),
            title: Some("editor + agent".into()),
            blocks: Vec::new(),
            layout: Some(RexLayoutNode::Split {
                direction: RexSplitDirection::Horizontal,
                ratio: 0.4,
                first: Box::new(RexLayoutNode::Block(Box::new(RexBlock {
                    id: "block:1".into(),
                    flavor: Some("com.superlogical.terminal.shell".into()),
                    title: Some("nvim".into()),
                    label: Some("editor".into()),
                    cwd: Some("/code/sheprd".into()),
                    pid: Some(1001),
                    exit_code: None,
                    exited: false,
                    status: None,
                }))),
                second: Box::new(RexLayoutNode::Split {
                    direction: RexSplitDirection::Vertical,
                    ratio: 0.7,
                    first: Box::new(RexLayoutNode::Block(Box::new(RexBlock {
                        id: "block:2".into(),
                        flavor: Some("com.superlogical.terminal.shell".into()),
                        title: Some("claude".into()),
                        label: None,
                        cwd: Some("/code/sheprd".into()),
                        pid: Some(1002),
                        exit_code: None,
                        exited: false,
                        status: Some(RexBlockStatus {
                            state: Some(ProgramState::Blocked),
                            app: Some("claude-code".into()),
                            title: Some("Approve command".into()),
                            msg: None,
                            progress: None,
                        }),
                    }))),
                    second: Box::new(RexLayoutNode::Block(Box::new(RexBlock {
                        id: "block:3".into(),
                        flavor: Some("com.superlogical.terminal.shell".into()),
                        title: Some("tests".into()),
                        label: None,
                        cwd: Some("/code/sheprd".into()),
                        pid: None,
                        exit_code: Some(0),
                        exited: true,
                        status: None,
                    }))),
                }),
            }),
        }],
    }
}

#[test]
fn rex_address_round_trips_colon_delimited_ids() {
    let addr = RexAddress::new("session:abc-123", "block:def-456").unwrap();
    let tid = addr.to_terminal_id().unwrap();
    assert!(RexAddress::is_rex(&tid));
    assert_eq!(RexAddress::parse(&tid).unwrap(), addr);

    let simple = RexAddress::new("s1", "b2").unwrap();
    let tid = simple.to_terminal_id().unwrap();
    assert_eq!(RexAddress::parse(&tid).unwrap(), simple);
}

#[test]
fn projects_rex_session_window_and_nested_splits_into_sheprd_panes() {
    let projected = project_sessions(&[sample_session()]);
    assert_eq!(projected.len(), 1);
    let session = &projected[0];
    assert_eq!(session.session_id, "session:abc");
    assert_eq!(session.label, "sheprd-dev");
    assert_eq!(session.cwd, Some(PathBuf::from("/code/sheprd")));
    assert_eq!(session.tabs.len(), 1);

    let tab = &session.tabs[0];
    assert_eq!(tab.window_id, "win-1");
    assert_eq!(tab.title.as_deref(), Some("editor + agent"));
    assert_eq!(tab.blocks.len(), 3);

    // Check projected pane tree geometry and ordering.
    match tab.panes.root() {
        Node::Split {
            axis,
            share,
            first,
            second,
        } => {
            assert_eq!(*axis, Axis::Row);
            assert_eq!(*share, Share::at(0.4));
            assert!(matches!(first.as_ref(), Node::Leaf(id) if id.as_str().ends_with("block:1")));
            assert!(matches!(
                second.as_ref(),
                Node::Split {
                    axis: Axis::Column,
                    share,
                    ..
                } if *share == Share::at(0.7)
            ));
        }
        Node::Leaf(_) => panic!("expected split root"),
    }

    // Check projected TerminalInfo metadata and OSC 7501 status.
    let agent_block = &tab.blocks[1];
    assert_eq!(agent_block.agent, AgentStatus::Blocked);
    assert_eq!(agent_block.reporter.as_deref(), Some("claude-code"));
    assert_eq!(agent_block.title.as_deref(), Some("Approve command"));
    assert_eq!(
        agent_block.labels.get(LABEL_SESSION).map(String::as_str),
        Some("session:abc")
    );
    assert_eq!(
        agent_block.labels.get(LABEL_WINDOW).map(String::as_str),
        Some("win-1")
    );
    assert_eq!(
        agent_block.labels.get(LABEL_BLOCK).map(String::as_str),
        Some("block:2")
    );
    assert_eq!(
        agent_block.labels.get(LABEL_FLAVOR).map(String::as_str),
        Some("com.superlogical.terminal.shell")
    );
    assert_eq!(
        tab.blocks[2].state,
        RunState::Exited(Exit { code: Some(0) })
    );
}

#[test]
fn tree_state_applies_incremental_control_events() {
    let mut tree = TreeState::from_sessions(&[sample_session()]);
    assert_eq!(tree.snapshot().len(), 3);

    let pwd_event = ControlFrame::Event {
        event: "block.pwd_changed".into(),
        session_id: Some("session:abc".into()),
        payload: json!({ "block_id": "block:1", "pwd": "/code/sheprd/crates" }),
    };
    let TreeEvent::Change(boxed) = tree.apply_event(&pwd_event) else {
        panic!("expected upsert");
    };
    let Change::Upsert(updated) = *boxed else {
        panic!("expected upsert");
    };
    assert_eq!(updated.cwd, Some(PathBuf::from("/code/sheprd/crates")));

    let status_event = ControlFrame::Event {
        event: "block.status_changed".into(),
        session_id: Some("session:abc".into()),
        payload: json!({
            "block_id": "block:2",
            "status": { "state": "done", "app": "claude-code", "title": "Finished" }
        }),
    };
    let TreeEvent::Change(boxed) = tree.apply_event(&status_event) else {
        panic!("expected upsert");
    };
    let Change::Upsert(done) = *boxed else {
        panic!("expected upsert");
    };
    assert_eq!(done.agent, AgentStatus::Done);
    assert_eq!(done.title.as_deref(), Some("Finished"));

    let close_event = ControlFrame::Event {
        event: "block.closed".into(),
        session_id: Some("session:abc".into()),
        payload: json!({ "block_id": "block:3" }),
    };
    let removed_id = RexAddress::new("session:abc", "block:3")
        .unwrap()
        .to_terminal_id()
        .unwrap();
    assert_eq!(
        tree.apply_event(&close_event),
        TreeEvent::Change(Box::new(Change::Removed(removed_id)))
    );
    assert_eq!(tree.snapshot().len(), 2);

    // Structural events and updates for unseen blocks trigger a full resync.
    let created = ControlFrame::Event {
        event: "block.created".into(),
        session_id: Some("session:abc".into()),
        payload: json!({ "block_id": "block:99" }),
    };
    assert_eq!(tree.apply_event(&created), TreeEvent::ResyncNeeded);

    let unseen_status = ControlFrame::Event {
        event: "block.status_changed".into(),
        session_id: Some("session:abc".into()),
        payload: json!({ "block_id": "block:unseen", "status": { "state": "working" } }),
    };
    assert_eq!(tree.apply_event(&unseen_status), TreeEvent::ResyncNeeded);
}
