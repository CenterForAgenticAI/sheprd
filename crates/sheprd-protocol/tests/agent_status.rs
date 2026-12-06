#![allow(clippy::unwrap_used, clippy::expect_used)]

use sheprd_protocol::AgentStatus;

#[test]
fn a_settled_agent_with_work_still_running_shows_working() {
    assert_eq!(AgentStatus::Idle.while_running(1), AgentStatus::Working);
    assert_eq!(AgentStatus::Done.while_running(3), AgentStatus::Working);
    assert_eq!(AgentStatus::Idle.while_running(0), AgentStatus::Idle);
    assert_eq!(AgentStatus::Done.while_running(0), AgentStatus::Done);
    // Waiting on the person, or not known, says so whatever runs.
    assert_eq!(AgentStatus::Blocked.while_running(2), AgentStatus::Blocked);
    assert_eq!(AgentStatus::Unknown.while_running(2), AgentStatus::Unknown);
    assert_eq!(AgentStatus::Working.while_running(0), AgentStatus::Working);
}
