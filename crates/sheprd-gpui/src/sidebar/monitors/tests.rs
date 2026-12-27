//! Which chats' monitors count, which workspace they count for, and when
//! the pulse gives the status slot back.

use super::{by_workspace, running, shown};
use crate::core_terminals::Host;
use crate::session_model::Sessions;
use sheprd_chat_protocol::{Activity, ActivityKind, ActivityState, Status, Transcript};
use sheprd_client::protocol::AgentStatus;
use sheprd_session::{Agent, Session};
use std::sync::Arc;

fn transcript(status: Status, activities: &[(ActivityKind, ActivityState)]) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = status;
    transcript.activities = activities
        .iter()
        .enumerate()
        .map(|(index, &(kind, state))| Activity {
            call_id: format!("toolu_{index}"),
            detail: None,
            finished_ms: (state != ActivityState::Running).then_some(2_000),
            hidden_steps: Vec::new(),
            kind,
            label: "gh pr checks --watch".into(),
            started_ms: 1_000,
            state,
            stoppable: true,
        })
        .collect();
    transcript
}

#[test]
fn only_running_monitors_of_a_live_agent_count() {
    use ActivityKind::{Monitor, Shell, Subagent};
    use ActivityState::{Failed, Finished, Killed, Running};
    let live = [
        (Monitor, Running),
        (Monitor, Running),
        (Monitor, Finished),
        (Monitor, Failed),
        (Monitor, Killed),
        (Shell, Running),
        (Subagent, Running),
    ];
    // A turn that ended leaves its monitors watching, as does one running.
    for status in [Status::Idle, Status::Working] {
        assert_eq!(running(&transcript(status.clone(), &live)), 2, "{status:?}");
    }
    // Shells and sub-agents are not monitors, and an ended monitor is gone.
    let others = [(Shell, Running), (Subagent, Running), (Monitor, Finished)];
    assert_eq!(running(&transcript(Status::Idle, &others)), 0);
    // An agent that exited or failed never reports its monitors ending.
    for status in [
        Status::Starting,
        Status::Exited {
            message: "exited".into(),
            restarts: false,
        },
        Status::Failed {
            message: "failed".into(),
            restarts: false,
        },
    ] {
        assert_eq!(running(&transcript(status.clone(), &live)), 0, "{status:?}");
    }
}

#[test]
fn the_pulse_fills_only_a_settled_slot() {
    // Nothing more pressing: the pulse counts every monitor.
    for status in [AgentStatus::Idle, AgentStatus::Unknown] {
        assert_eq!(shown(3, status, false, false), 3, "{status:?}");
    }
    // Every other mark keeps its slot.
    for status in [
        AgentStatus::Working,
        AgentStatus::Blocked,
        AgentStatus::Done,
    ] {
        assert_eq!(shown(3, status, false, false), 0, "{status:?}");
    }
    assert_eq!(shown(3, AgentStatus::Idle, true, false), 0, "removing");
    assert_eq!(shown(3, AgentStatus::Idle, false, true), 0, "closed");
    // No monitor running, no pulse.
    assert_eq!(shown(0, AgentStatus::Idle, false, false), 0);
}

fn agent(pane: &str, workspace: &str) -> Agent {
    Agent {
        focused: false,
        identity: Some("claude".into()),
        name: "Claude".into(),
        pane: pane.into(),
        status: AgentStatus::Idle,
        tab: "t0".into(),
        workspace: workspace.into(),
    }
}

fn sessions() -> Sessions {
    Sessions {
        herdr_1: Some(Arc::new(Session {
            agents: vec![agent("p1", "w0"), agent("p2", "w0"), agent("p3", "w1")],
            ..Session::default()
        })),
        core: Some(Arc::new(Session {
            agents: vec![agent("t9", "kept"), agent("t8", "w1")],
            ..Session::default()
        })),
        ..Sessions::default()
    }
}

#[test]
fn monitors_count_for_the_workspace_their_chat_works_in() -> sheprd_backend::Result<()> {
    let sessions = sessions();
    let core =
        crate::chat::core_pane::key_on(&Host::Local, &sheprd_backend::TerminalId::new("t9")?);
    let chats = [("p1", 1), ("p2", 2), (core.as_str(), 1)];
    let found = by_workspace(&sessions, (true, &Host::Local), &chats);
    assert_eq!(found.get("w0"), Some(&3));
    assert_eq!(found.get("kept"), Some(&1));
    // Neither w1's Herdr 1 agent nor its herdr-core one runs a monitor.
    assert_eq!(found.get("w1"), None);
    // Another host's Herdr 1 panes may reuse these ids, and the window's
    // Herdr 1 chats are its selected host's, so they count there only.
    let elsewhere = by_workspace(&sessions, (false, &Host::Local), &chats);
    assert_eq!(elsewhere.get("w0"), None);
    assert_eq!(elsewhere.get("kept"), Some(&1));
    // No chat runs a monitor: nothing counts.
    assert!(by_workspace(&sessions, (true, &Host::Local), &[]).is_empty());
    Ok(())
}
