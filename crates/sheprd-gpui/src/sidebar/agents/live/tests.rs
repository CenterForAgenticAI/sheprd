//! An agent shows what its chat says, what an ended turn left running shows
//! where nothing more pressing does, and tabs and workspaces follow.

#![allow(clippy::unwrap_used)]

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
        said: None,
        turn,
    }
}

/// How an idle-reported agent reads while its chat says `standing`.
fn saying(standing: Standing, running: usize) -> Reading {
    Reading {
        said: Some(Said {
            ended_ms: Some(1_000_000),
            question: false,
            standing,
            started_ms: standing.in_turn().then_some(1_000_000),
        }),
        ..reading(
            turn_status(AgentStatus::Idle, standing, AgentStatus::Done),
            running,
            0,
        )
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

#[test]
fn a_row_says_in_a_word_what_its_mark_cannot() {
    let minute = 60_000;
    let word = |reading: Reading, after: u64| {
        let word = reading.word(1_000_000 + after).unwrap();
        // Fluent isolates a count from the text around it.
        let text = word.text.replace(['\u{2068}', '\u{2069}'], "");
        (text, word.quiet, word.time)
    };
    let says = |text: &str, quiet, time| (text.to_owned(), quiet, time);
    assert_eq!(
        word(saying(Standing::Asking, 0), 0),
        says("Permission", false, false)
    );
    let mut question = saying(Standing::Asking, 0);
    question.said.as_mut().unwrap().question = true;
    assert_eq!(word(question, 0), says("Question", false, false));
    assert_eq!(
        word(saying(Standing::SignIn, 0), 0),
        says("Sign in", false, false)
    );
    assert_eq!(
        word(saying(Standing::Failed, 0), 0),
        says("Failed", false, false)
    );
    assert_eq!(
        word(saying(Standing::Starting, 0), 0),
        says("Starting", true, false)
    );
    assert_eq!(
        word(saying(Standing::Idle, 2), 0),
        says("2 running", true, false)
    );
    let working = saying(Standing::Working, 1);
    assert_eq!(word(working, 59_999), says("<1m", false, true));
    assert_eq!(word(working, 4 * minute), says("4m", false, true));
    assert_eq!(word(working, 65 * minute), says("1h 5m", false, true));
    let idle = saying(Standing::Idle, 0);
    for (after, text) in [
        (0, "now"),
        (3 * minute, "3m"),
        (119 * minute, "1h"),
        (50 * 60 * minute, "2d"),
    ] {
        assert_eq!(word(idle, after), says(text, true, true));
    }
    // An agent with no chat here has only the daemon's status.
    assert_eq!(reading(AgentStatus::Working, 0, 0).word(0), None);
}

#[test]
fn a_mark_tells_a_failure_and_background_work_apart() {
    let mark = |reading: Reading| reading.row_mark();
    assert_eq!(mark(saying(Standing::Failed, 0)), Some(ChatMark::Failed));
    assert_eq!(
        mark(saying(Standing::Starting, 0)),
        Some(ChatMark::Starting)
    );
    assert_eq!(mark(saying(Standing::Idle, 1)), Some(ChatMark::Background));
    for plain in [
        saying(Standing::Working, 1),
        saying(Standing::Asking, 1),
        saying(Standing::SignIn, 0),
        saying(Standing::Idle, 0),
    ] {
        assert_eq!(mark(plain), None, "{plain:?}");
    }
}

#[test]
fn a_tab_draws_a_mark_only_when_it_speaks_for_every_agent_in_that_state() {
    let tab = |agents: &[Reading]| {
        tab_status(
            AgentStatus::Idle,
            agents.iter().map(|reading| (AgentStatus::Idle, *reading)),
        )
    };
    let failed = saying(Standing::Failed, 0);
    let shell = saying(Standing::Idle, 1);
    assert_eq!(
        tab(&[failed]),
        (AgentStatus::Blocked, Some(ChatMark::Failed))
    );
    assert_eq!(
        tab(&[failed, saying(Standing::Asking, 0)]),
        (AgentStatus::Blocked, None),
        "a question is not hidden behind a failure"
    );
    let shared = |marks: &[ChatMark]| {
        shared_mark(
            AgentStatus::Blocked,
            marks.iter().map(|mark| (AgentStatus::Blocked, Some(*mark))),
        )
    };
    let (failure, other) = (ChatMark::Failed, ChatMark::Starting);
    assert_eq!(shared(&[failure, failure]), Some(failure));
    assert_eq!(
        shared(&[failure, other]),
        None,
        "two marks share no one mark"
    );
    assert_eq!(shared(&[other, failure]), None);
    assert_eq!(
        tab(&[shell, saying(Standing::Idle, 0)]),
        (AgentStatus::Working, Some(ChatMark::Background))
    );
    assert_eq!(
        tab(&[shell, saying(Standing::Working, 0)]),
        (AgentStatus::Working, None),
        "an agent at work still spins"
    );
}
