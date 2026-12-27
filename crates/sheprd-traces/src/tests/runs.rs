use super::*;
use crate::{Run, RunsQuery, store::MOST_RUNS as MOST};
use rusqlite::params;

const MINUTE: i64 = 60_000;

/// A session's id, which is its host's too, the host's kind, and its events.
type Seed<'a> = (&'a str, &'a str, &'a [(i64, &'a str)]);

fn store(sessions: &[Seed<'_>]) -> Store {
    let store = Store::in_memory().unwrap();
    let db = &store.connection;
    for (id, kind, events) in sessions {
        db.execute(
            "INSERT INTO hosts(host_id,label,os,kind) VALUES (?1,?1,'test',?2)",
            [id, kind],
        )
        .unwrap();
        let updated = events.iter().map(|(at, _)| *at).max();
        db.execute(
            "INSERT INTO sessions(session_id,host_id,native_id,user,agent,updated_at)
             VALUES (?1,?1,?1,'me','claude',?2)",
            params![id, updated],
        )
        .unwrap();
        for (seq, (at, kind)) in events.iter().enumerate() {
            db.execute(
                "INSERT INTO events(session_id,seq,kind,at,text) VALUES (?1,?2,?3,?4,'')",
                params![id, seq as i64, kind, at],
            )
            .unwrap();
        }
    }
    store
}

fn runs(store: &Store, now: i64) -> Vec<Run> {
    let query = RunsQuery {
        now,
        ..Default::default()
    };
    store.runs(&query).unwrap().sessions.remove(0).runs
}

fn run(start: i64, end: Option<i64>) -> Run {
    Run { start, end }
}

#[test]
fn a_run_goes_from_a_prompt_to_the_end_of_its_answer() {
    let store = store(&[(
        "box",
        "peer",
        &[
            (0, "user"),
            (MINUTE, "agent"),
            (2 * MINUTE, "tool_call"),
            (12 * MINUTE, "tool_result"),
            (13 * MINUTE, "agent"),
            (18 * MINUTE, "user"),
            (19 * MINUTE, "tool_call"),
        ],
    )]);
    let first = run(0, Some(13 * MINUTE));
    // A tool at work is silent; one silent for long was cut off.
    assert_eq!(runs(&store, 30 * MINUTE), [first, run(18 * MINUTE, None)]);
    assert_eq!(
        runs(&store, 60 * MINUTE),
        [first, run(18 * MINUTE, Some(19 * MINUTE))]
    );
    // What came later is not there yet, and a reply just made may go on.
    assert_eq!(runs(&store, 13 * MINUTE + 1), [run(0, None)]);
    assert_eq!(runs(&store, 15 * MINUTE), [first]);
}

#[test]
fn blocks_of_one_time_keep_the_order_they_were_written_in() {
    // Among kinds, `agent` sorts before `thinking`.
    let ended = store(&[(
        "box",
        "peer",
        &[(0, "user"), (MINUTE, "thinking"), (MINUTE, "agent")],
    )]);
    assert_eq!(runs(&ended, 3 * MINUTE), [run(0, Some(MINUTE))]);
    let going = store(&[(
        "box",
        "peer",
        &[(0, "user"), (MINUTE, "agent"), (MINUTE, "tool_call")],
    )]);
    assert_eq!(runs(&going, 3 * MINUTE), [run(0, None)]);
}

#[test]
fn it_says_when_sessions_are_left_out() {
    let ids: Vec<String> = (0..=MOST).map(|n| format!("s{n}")).collect();
    let events: Vec<[(i64, &str); 1]> = (0..=MOST).map(|n| [(n as i64, "user")]).collect();
    let seeds: Vec<Seed<'_>> = ids
        .iter()
        .zip(&events)
        .map(|(id, events)| (id.as_str(), "peer", &events[..]))
        .collect();
    let found = |seeds| {
        let query = RunsQuery {
            now: MINUTE,
            ..Default::default()
        };
        store(seeds).runs(&query).unwrap()
    };
    let all = found(&seeds[1..]);
    assert_eq!((all.sessions.len(), all.truncated), (MOST, false));
    let most = found(&seeds);
    assert_eq!((most.sessions.len(), most.truncated), (MOST, true));
    assert_eq!(most.sessions[0].session.id, "s1", "the oldest is left out");
}

#[test]
fn a_long_silence_parts_two_runs() {
    let store = store(&[("box", "peer", &[(0, "user"), (90 * MINUTE, "tool_result")])]);
    assert_eq!(
        runs(&store, 200 * MINUTE),
        [
            run(0, Some(1000)),
            run(90 * MINUTE, Some(90 * MINUTE + 1000))
        ]
    );
}

#[test]
fn sessions_are_picked_by_where_and_when_they_ran() {
    let events: &[(i64, &str)] = &[(MINUTE, "user")];
    let store = store(&[
        ("away", "peer", &[(2 * MINUTE, "user")]),
        ("here", "local", events),
        ("mine", "peer", events),
    ]);
    let ids = |query: RunsQuery<'_>| -> Vec<(String, bool)> {
        let found = store.runs(&query).unwrap();
        found
            .sessions
            .into_iter()
            .map(|one| (one.session.id, one.local))
            .collect()
    };
    let all = RunsQuery {
        now: 5 * MINUTE,
        local: Some("mine"),
        ..Default::default()
    };
    let named = |id: &str, local| (id.to_owned(), local);
    assert_eq!(
        ids(all),
        [
            named("here", true),
            named("mine", true),
            named("away", false)
        ]
    );
    let away = [named("away", false)];
    assert_eq!(
        ids(RunsQuery {
            remote: true,
            ..all
        }),
        away
    );
    assert_eq!(
        ids(RunsQuery {
            host: Some("away"),
            ..all
        }),
        away
    );
    assert_eq!(
        ids(RunsQuery {
            since: 2 * MINUTE,
            ..all
        }),
        away
    );
    let codex = RunsQuery {
        agent: Some(AgentKind::Codex),
        ..all
    };
    assert!(ids(codex).is_empty());
}
