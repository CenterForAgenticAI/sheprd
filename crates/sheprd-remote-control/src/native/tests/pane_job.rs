//! A terminal pane says what runs in front of its shell, so a phone's row
//! shows the command rather than the folder.

use super::*;
use crate::hub::Job;
use model::{Home, Sources};

fn home(layout: &Layout) -> Home {
    Home::project(Sources {
        labels: &Default::default(),
        checkouts: &Default::default(),
        recognized: &Default::default(),
        computer: "Studio",
        favorites: &Default::default(),
        fingerprint: "FP",
        layout,
        load: None,
        summaries: HashMap::new(),
        pull_requests: &Default::default(),
        shortcuts_ms: 0,
        tags: Default::default(),
        version: "20261109.1",
        unread: &Default::default(),
        waiting: 0,
    })
}

fn wire_pane(job: Option<Job>) -> serde_json::Value {
    let mut layout = layout(EndpointId::random());
    layout.workspaces[0].terminals[0].panes[0].job = job;
    let home = home(&layout);
    serde_json::to_value(&home.workspaces[0].terminals[0].panes[0]).unwrap()
}

#[test]
fn a_running_job_sends_its_command() {
    let wire = wire_pane(Some(Job::Running {
        command: "cargo test".into(),
    }));
    assert_eq!(
        wire["job"],
        serde_json::json!({ "state": "running", "command": "cargo test" })
    );
}

#[test]
fn an_idle_shell_says_so() {
    assert_eq!(
        wire_pane(Some(Job::Idle))["job"],
        serde_json::json!({ "state": "idle" })
    );
}

#[test]
fn an_unknown_job_is_left_out() {
    let wire = wire_pane(None);
    assert!(wire.get("job").is_none(), "{wire}");
}

#[test]
fn an_older_server_without_a_job_still_decodes() {
    let pane: model::Pane = serde_json::from_value(serde_json::json!({
        "pane": "p2", "label": null, "cwd": "/work", "focused": true
    }))
    .unwrap();
    assert_eq!(pane.job, None);
    assert!(pane.agent.is_none());
    assert!(!pane.transcript);
}

#[test]
fn split_tab_marks_each_observable_agent_pane_with_transcript() {
    let mut layout = layout(EndpointId::random());
    let terminal = &mut layout.workspaces[0].terminals[0];
    terminal.panes = vec![
        TerminalPane {
            pane: "p2".into(),
            label: Some("main".into()),
            cwd: Some("/work".into()),
            focused: true,
            job: None,
        },
        TerminalPane {
            pane: "p3".into(),
            label: Some("sibling".into()),
            cwd: Some("/work".into()),
            focused: false,
            job: None,
        },
        TerminalPane {
            pane: "p4".into(),
            label: Some("shell".into()),
            cwd: Some("/work".into()),
            focused: false,
            job: None,
        },
    ];
    let primary = crate::hub::TerminalAgent {
        boot: "b".into(),
        name: Some("codex".into()),
        status: AgentStatus::Blocked,
        pane: "p2".into(),
        title: Some("Primary".into()),
        changed_ms: None,
    };
    let sibling = crate::hub::TerminalAgent {
        boot: "b".into(),
        name: Some("claude".into()),
        status: AgentStatus::Working,
        pane: "p3".into(),
        title: Some("Sibling".into()),
        changed_ms: None,
    };
    terminal.agent = Some(primary.clone());
    terminal.agents = vec![primary, sibling];

    let home = home(&layout);
    let panes = &home.workspaces[0].terminals[0].panes;
    assert!(panes[0].transcript, "primary observable pane");
    assert!(panes[1].transcript, "sibling observable pane");
    assert!(!panes[2].transcript, "plain shell pane");
    assert!(
        panes[0].agent.is_none(),
        "the primary is already on the tab"
    );
    assert!(panes[2].agent.is_none());
    let wire = serde_json::to_value(&panes[1]).unwrap();
    assert_eq!(wire["agent"]["pane"], "p3");
    assert_eq!(wire["agent"]["status"], "working");
    assert_eq!(wire["agent"]["transcript"], true);
    let wire_shell = serde_json::to_value(&panes[2]).unwrap();
    assert!(wire_shell.get("transcript").is_none());
}
