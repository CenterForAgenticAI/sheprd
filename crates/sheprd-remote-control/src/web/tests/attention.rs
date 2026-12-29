//! The badge's count: who needs an answer, and who finished unseen.

use super::*;
use crate::{
    hub::{ChatRow, Terminal, TerminalAgent, Workspace},
    web::attention::{ChatFacts, Opened},
};
use sheprd_chat_protocol::EndpointId;
use sheprd_client::protocol::AgentStatus;
use std::collections::BTreeSet;

pub(super) fn chat(pane: &str, status: AgentStatus) -> ChatRow {
    ChatRow {
        named: true,
        pane: pane.to_owned(),
        tab: format!("tab-{pane}"),
        endpoint: EndpointId::random(),
        agent: None,
        title: String::new(),
        status,
    }
}

fn terminal(pane: &str, status: AgentStatus) -> Terminal {
    Terminal {
        tab: format!("tab-{pane}"),
        label: String::new(),
        cwd: None,
        panes: Vec::new(),
        zoomed: false,
        agent: Some(TerminalAgent {
            boot: "b".into(),
            name: None,
            status,
            pane: pane.to_owned(),
            title: None,
            // Finished after the marks began: news unless read.
            changed_ms: Some(1),
        }),
        agents: Vec::new(),
        convert: None,
    }
}

pub(super) fn layout(chats: Vec<ChatRow>, terminals: Vec<Terminal>) -> Layout {
    Layout {
        workspaces: vec![Workspace {
            id: "w1".to_owned(),
            label: "work".to_owned(),
            branch: None,
            cwd: "/work".to_owned(),
            session: None,
            worktree: None,
            chats,
            terminals,
        }],
        ..Layout::default()
    }
}

pub(super) fn panes<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
    names.into_iter().map(str::to_owned).collect()
}

/// A chat whose last reply came after the marks began, asking nothing.
fn no_questions(_: &str) -> ChatFacts {
    ChatFacts {
        deferred: false,
        nested: false,
        finish: Some(1),
        questions: 0,
    }
}

pub(super) fn finished_at(ms: u64) -> impl Fn(&str) -> ChatFacts {
    move |_| ChatFacts {
        deferred: false,
        nested: false,
        finish: Some(ms),
        questions: 0,
    }
}

#[test]
fn finished_blocked_and_asking_agents_count_once_each() {
    let layout = layout(
        vec![
            chat("done", AgentStatus::Done),
            chat("asking", AgentStatus::Working),
            chat("both", AgentStatus::Blocked),
            chat("working", AgentStatus::Working),
            chat("idle", AgentStatus::Idle),
        ],
        vec![
            terminal("term-done", AgentStatus::Done),
            terminal("term-blocked", AgentStatus::Blocked),
            terminal("term-unknown", AgentStatus::Unknown),
        ],
    );
    let questions = |pane: &str| ChatFacts {
        deferred: false,
        nested: false,
        // Only chats that finished have a reply.
        finish: (pane == "done").then_some(1),
        questions: match pane {
            "asking" => 1,
            "both" => 3,
            _ => 0,
        },
    };
    let reply = Opened::default().seen(&layout, questions).into_read_reply();
    assert_eq!(reply.requests, panes(["asking", "both", "term-blocked"]));
    assert_eq!(
        Opened::default().needing(&layout, questions),
        panes(["asking", "both", "done", "term-blocked", "term-done"])
    );
}

#[test]
fn opening_a_finished_agent_stops_it_counting_until_it_finishes_again() {
    let opened = Opened::default();
    let done = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    assert_eq!(opened.needing(&done, finished_at(1)), panes(["p"]));

    opened.open(&done, "p", finished_at(1));
    assert_eq!(opened.needing(&done, finished_at(1)), panes([]));

    let working = layout(vec![chat("p", AgentStatus::Working)], Vec::new());
    assert_eq!(opened.needing(&working, finished_at(1)), panes([]));
    assert_eq!(opened.needing(&done, finished_at(2)), panes(["p"]));
}

#[test]
fn opening_an_agent_still_working_does_not_hide_its_finish() {
    let opened = Opened::default();
    let working = layout(vec![chat("p", AgentStatus::Working)], Vec::new());
    opened.open(&working, "p", finished_at(1));
    let done = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    assert_eq!(opened.needing(&done, finished_at(2)), panes(["p"]));
}

#[test]
fn opening_does_not_hide_a_question() {
    let opened = Opened::default();
    let blocked = layout(vec![chat("p", AgentStatus::Blocked)], Vec::new());
    opened.open(&blocked, "p", no_questions);
    assert_eq!(opened.needing(&blocked, no_questions), panes(["p"]));
}

#[test]
fn opening_tells_views_of_the_count_once() {
    let opened = Opened::default();
    let mut changed = opened.changed();
    let done = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    opened.open(&done, "p", no_questions);
    assert!(changed.has_changed().unwrap());
    changed.mark_unchanged();
    opened.open(&done, "p", no_questions);
    assert!(!changed.has_changed().unwrap());
}

#[test]
fn an_agent_that_finishes_in_an_open_view_was_seen() {
    let opened = Opened::default();
    let working = layout(vec![chat("p", AgentStatus::Working)], Vec::new());
    let done = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    opened.begin(&working, "p", no_questions);
    assert_eq!(opened.needing(&done, no_questions), panes([]));
    opened.end(&done, "p", no_questions);
    assert_eq!(opened.needing(&done, no_questions), panes([]));
}

#[test]
fn a_finish_nothing_asked_about_while_the_view_was_open_was_seen() {
    let opened = Opened::default();
    let working = layout(vec![chat("p", AgentStatus::Working)], Vec::new());
    let done = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    opened.begin(&working, "p", no_questions);
    opened.end(&done, "p", no_questions);
    assert_eq!(opened.needing(&done, no_questions), panes([]));
}

#[test]
fn an_agent_that_finishes_after_its_last_view_closed_counts() {
    let opened = Opened::default();
    let working = layout(vec![chat("p", AgentStatus::Working)], Vec::new());
    let done = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    opened.begin(&working, "p", finished_at(1));
    opened.begin(&working, "p", finished_at(1));
    opened.end(&working, "p", finished_at(1));
    assert_eq!(opened.needing(&done, finished_at(2)), panes([]));
    opened.end(&done, "p", finished_at(2));
    let again = Opened::default();
    again.begin(&working, "p", finished_at(1));
    again.end(&working, "p", finished_at(1));
    assert_eq!(again.needing(&done, finished_at(2)), panes(["p"]));
}

#[test]
fn a_chat_that_finished_again_between_two_looks_counts_again() {
    let opened = Opened::default();
    let done = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    opened.open(&done, "p", finished_at(1));
    assert_eq!(opened.needing(&done, finished_at(1)), panes([]));
    // Nothing saw it working: the only sign is a later finish.
    assert_eq!(opened.needing(&done, finished_at(2)), panes(["p"]));
}

#[test]
fn a_terminal_that_finished_again_between_two_looks_counts_again() {
    let opened = Opened::default();
    let finished = |ms| {
        let mut terminal = terminal("p", AgentStatus::Done);
        if let Some(agent) = &mut terminal.agent {
            agent.changed_ms = Some(ms);
        }
        layout(Vec::new(), vec![terminal])
    };
    opened.open(&finished(1), "p", no_questions);
    assert_eq!(opened.needing(&finished(1), no_questions), panes([]));
    assert_eq!(opened.needing(&finished(2), no_questions), panes(["p"]));
}

#[test]
fn inbox_defer_keeps_unread_without_badging_and_never_hides_questions() {
    let opened = Opened::default();
    let home = layout(vec![chat("p", AgentStatus::Done)], Vec::new());
    let seen = opened.seen(&home, |_| ChatFacts {
        deferred: true,
        ..no_questions("p")
    });
    assert_eq!(seen.unread, panes(["p"]));
    assert!(seen.needing.is_empty());
    let answer = seen.into_read_reply();
    assert_eq!(answer.deferred, panes(["p"]));
    assert!(answer.requests.is_empty());
    assert_eq!(
        opened.needing(&home, |_| ChatFacts {
            deferred: true,
            nested: false,
            questions: 1,
            finish: Some(1)
        }),
        panes(["p"])
    );
}

#[test]
fn a_nested_chat_is_on_the_badge_only_while_it_needs_an_answer() {
    let opened = Opened::default();
    let home = layout(
        vec![
            chat("caller", AgentStatus::Done),
            chat("worker", AgentStatus::Done),
        ],
        Vec::new(),
    );
    let facts = |questions| {
        move |pane: &str| ChatFacts {
            nested: pane == "worker",
            questions: if pane == "worker" { questions } else { 0 },
            ..no_questions(pane)
        }
    };
    let seen = opened.seen(&home, facts(0));
    assert_eq!(seen.badge, 1);
    // It still counts for the alerts it closes, and shows unread.
    assert_eq!(seen.needing, panes(["caller", "worker"]));
    assert_eq!(seen.unread, panes(["caller", "worker"]));
    assert_eq!(seen.into_read_reply().deferred, panes(["worker"]));

    let asking = opened.seen(&home, facts(1));
    assert_eq!(asking.badge, 2);
    let reply = asking.into_read_reply();
    assert_eq!(reply.requests, panes(["worker"]));
    assert!(reply.deferred.is_empty());
}

#[test]
fn a_chat_nests_only_under_a_caller_that_is_listed() {
    use crate::{control::favorites::Favorites, hub::Summary, native::nesting::nested};
    use sheprd_chat_protocol::inbox;
    let caller = chat("caller", AgentStatus::Idle);
    let worker = chat("worker", AgentStatus::Idle);
    let run_by = |row: &ChatRow| Summary {
        creator: Some(row.endpoint.chat_target()),
        managed: true,
        ..Summary::default()
    };
    let managed = ("worker".to_owned(), run_by(&caller));
    let both = layout(vec![caller.clone(), worker.clone()], Vec::new());
    let none = Favorites::default();
    let list = |layout: &Layout, summaries: Vec<(String, Summary)>| {
        nested(layout, &summaries.into_iter().collect(), &none)
    };
    assert_eq!(list(&both, vec![managed.clone()]), panes(["worker"]));
    // Closed, put away, or run by its own worker: each keeps its row.
    let alone = layout(vec![worker.clone()], Vec::new());
    assert_eq!(list(&alone, vec![managed.clone()]), panes([]));
    let away = Summary {
        inbox: Some(inbox::State {
            settled: true,
            ..inbox::State::default()
        }),
        ..Summary::default()
    };
    let put_away = vec![managed.clone(), ("caller".to_owned(), away.clone())];
    assert_eq!(list(&both, put_away), panes([]));
    // One put away that needs an answer is listed again, its worker under it.
    let asking = Summary {
        questions: 1,
        ..away.clone()
    };
    let asks = vec![managed.clone(), ("caller".to_owned(), asking)];
    assert_eq!(list(&both, asks), panes(["worker"]));
    let stopped = ChatRow {
        status: AgentStatus::Blocked,
        ..caller.clone()
    };
    let blocked = layout(vec![stopped, worker.clone()], Vec::new());
    let stuck = vec![managed.clone(), ("caller".to_owned(), away.clone())];
    assert_eq!(list(&blocked, stuck), panes(["worker"]));
    let circle = vec![managed, ("caller".to_owned(), run_by(&worker))];
    assert_eq!(list(&both, circle), panes([]));
}
