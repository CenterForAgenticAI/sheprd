//! An agent row spins while its chat still runs something after the turn,
//! and settles back to the daemon's status once that ends.

use super::shown_status;
use sheprd_chat_protocol::{Activity, ActivityKind, ActivityState, Status, Transcript};
use sheprd_client::protocol::AgentStatus;

fn transcript(status: Status, kind: ActivityKind, state: ActivityState) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = status;
    transcript.activities = vec![Activity {
        call_id: "toolu_bg".into(),
        detail: None,
        finished_ms: (state != ActivityState::Running).then_some(2_000),
        kind,
        label: "npm run dev".into(),
        started_ms: 1_000,
        state,
        stoppable: false,
    }];
    transcript
}

#[test]
fn a_finished_turn_with_a_shell_still_running_shows_working() {
    let shell = transcript(Status::Idle, ActivityKind::Shell, ActivityState::Running);
    for reported in [AgentStatus::Idle, AgentStatus::Done] {
        assert_eq!(
            shown_status(reported, Some(&shell)),
            AgentStatus::Working,
            "{reported:?}"
        );
    }
    // Whatever the chat counts as still running keeps it working.
    for kind in [
        ActivityKind::Subagent,
        ActivityKind::Monitor,
        ActivityKind::Other,
    ] {
        let running = transcript(Status::Idle, kind, ActivityState::Running);
        assert_eq!(
            shown_status(AgentStatus::Idle, Some(&running)),
            AgentStatus::Working,
            "{kind:?}"
        );
    }
}

#[test]
fn the_reported_status_returns_once_the_shell_ends() {
    for ended in [
        ActivityState::Finished,
        ActivityState::Failed,
        ActivityState::Killed,
    ] {
        let shell = transcript(Status::Idle, ActivityKind::Shell, ended);
        assert_eq!(
            shown_status(AgentStatus::Idle, Some(&shell)),
            AgentStatus::Idle
        );
        assert_eq!(
            shown_status(AgentStatus::Done, Some(&shell)),
            AgentStatus::Done
        );
    }
    // Without a chat in this window, the daemon's status stands.
    assert_eq!(shown_status(AgentStatus::Idle, None), AgentStatus::Idle);
}

#[test]
fn an_agent_waiting_on_the_user_or_gone_keeps_its_status() {
    let shell = transcript(Status::Idle, ActivityKind::Shell, ActivityState::Running);
    for reported in [AgentStatus::Blocked, AgentStatus::Unknown] {
        assert_eq!(shown_status(reported, Some(&shell)), reported);
    }
    // An agent that exited hears no more of its shell.
    for status in [
        Status::Exited {
            message: "exited".into(),
            restarts: false,
        },
        Status::Failed {
            message: "failed".into(),
        },
    ] {
        let shell = transcript(status, ActivityKind::Shell, ActivityState::Running);
        assert_eq!(
            shown_status(AgentStatus::Idle, Some(&shell)),
            AgentStatus::Idle
        );
    }
}
