//! An agent shows what its chat says, what an ended turn left running shows
//! where nothing more pressing does, and tabs and workspaces follow.

use super::*;

const STATUSES: [AgentStatus; 5] = [
    AgentStatus::Idle,
    AgentStatus::Working,
    AgentStatus::Blocked,
    AgentStatus::Done,
    AgentStatus::Unknown,
];

fn reading(turn: AgentStatus, running: usize, monitors: usize) -> Reading {
    Reading {
        monitors,
        running,
        turn,
    }
}

#[test]
fn a_chat_that_works_or_waits_outweighs_what_the_daemon_heard() {
    for reported in STATUSES {
        let shown = |standing| turn_status(reported, standing, AgentStatus::Done);
        assert_eq!(shown(Standing::Working), AgentStatus::Working);
        for waiting in [Standing::Asking, Standing::Failed, Standing::SignIn] {
            assert_eq!(shown(waiting), AgentStatus::Blocked, "{waiting:?}");
        }
        // A chat still opening says nothing yet.
        assert_eq!(shown(Standing::Starting), reported);
    }
}

#[test]
fn a_chat_at_rest_never_shows_a_turn_the_daemon_missed_the_end_of() {
    for standing in [Standing::Idle, Standing::Exited] {
        for stale in [AgentStatus::Working, AgentStatus::Blocked] {
            assert_eq!(
                turn_status(stale, standing, rest(true, false)),
                AgentStatus::Done
            );
            assert_eq!(
                turn_status(stale, standing, rest(true, true)),
                AgentStatus::Idle
            );
            assert_eq!(
                turn_status(stale, standing, rest(false, false)),
                AgentStatus::Idle
            );
        }
        // Whether it was seen is the daemon's to say.
        for reported in [AgentStatus::Idle, AgentStatus::Done] {
            assert_eq!(turn_status(reported, standing, AgentStatus::Done), reported);
        }
    }
}

#[test]
fn what_runs_past_the_turn_reads_as_working_unless_a_mark_would_be_lost() {
    let idle = reading(AgentStatus::Idle, 1, 0);
    assert_eq!(
        [idle.row(), idle.tab(), idle.workspace(), idle.turn()],
        [
            AgentStatus::Working,
            AgentStatus::Working,
            AgentStatus::Working,
            AgentStatus::Idle
        ]
    );
    // The row has an unread dot; a tab and a workspace only their status.
    let done = reading(AgentStatus::Done, 1, 0);
    assert_eq!(
        [done.row(), done.tab(), done.workspace(), done.turn()],
        [
            AgentStatus::Working,
            AgentStatus::Done,
            AgentStatus::Done,
            AgentStatus::Done
        ]
    );
    // A workspace shows a pulse for its monitors.
    let watching = reading(AgentStatus::Idle, 1, 1);
    assert_eq!(watching.row(), AgentStatus::Working);
    assert_eq!(watching.workspace(), AgentStatus::Idle);
    for turn in [AgentStatus::Blocked, AgentStatus::Unknown] {
        let busy = reading(turn, 2, 0);
        assert_eq!([busy.row(), busy.tab(), busy.workspace()], [turn; 3]);
    }
}

#[test]
fn a_rollup_follows_its_most_pressing_agent_once_one_differs() {
    use AgentStatus::{Blocked, Done, Idle, Working};
    // The daemon's own word stands while every agent shows as reported.
    assert_eq!(rollup(Working, [(Idle, Idle)]), Working);
    assert_eq!(rollup(Working, []), Working);
    assert_eq!(rollup(Idle, [(Idle, Blocked), (Working, Working)]), Blocked);
    assert_eq!(rollup(Working, [(Working, Idle), (Idle, Idle)]), Idle);
    // A finished agent never hides another that starts working.
    assert_eq!(rollup(Done, [(Done, Done), (Idle, Working)]), Working);
}
