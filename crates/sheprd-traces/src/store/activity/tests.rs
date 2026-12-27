#![allow(clippy::unwrap_used)]

use crate::{
    Store,
    store::activity::{DAILY, RAW, installed},
};
use rusqlite::{StatementStatus, params};

const DAY: i64 = 86_400_000;

fn seed(store: &Store) {
    let db = &store.connection;
    db.execute_batch(
        "INSERT INTO hosts(host_id,label,os,kind) VALUES
            ('a','a','test','local'), ('b','b','test','peer');
         INSERT INTO sessions(session_id,host_id,native_id,user,agent) VALUES
            ('one','a','1','me','codex'), ('two','b','2','me','codex'),
            ('three','a','3','me','claude');",
    )
    .unwrap();
    for (seq, (session, at, kind)) in [
        ("one", Some(-1000), "agent"),
        ("one", Some(0), "user"),
        ("one", Some(DAY - 1), "agent"),
        ("two", Some(DAY - 1), "user"),
        ("three", Some(DAY), "user"),
        ("one", Some(DAY), "agent"),
        ("one", Some(DAY + 1), "user"),
        ("one", Some(2 * DAY + 1), "agent"),
        ("one", None, "user"),
        ("two", Some(DAY), "tool_call"),
        ("one", Some(DAY - 2), "agent"),
    ]
    .into_iter()
    .enumerate()
    {
        db.execute(
            "INSERT OR IGNORE INTO events(session_id,seq,at,kind,text) VALUES (?1,?2,?3,?4,'')",
            params![session, seq as i64, at, kind],
        )
        .unwrap();
    }
}

fn compare(store: &Store) {
    for hosts in [None, Some(&[][..]), Some(&["a"][..]), Some(&["a", "b"][..])] {
        for (since, until) in [
            (-1000, DAY),
            (0, i64::MAX),
            (1, DAY - 2),
            (DAY - 1, DAY - 1),
            (DAY - 1, DAY),
            (DAY, DAY + 1),
            (1, 2 * DAY),
            (DAY + 1, DAY - 1),
            (3 * DAY, i64::MAX),
        ] {
            assert_eq!(
                store.activity_for(since, until, hosts).unwrap(),
                store.query_activity(RAW, since, until, hosts).unwrap(),
                "{since}..={until} {hosts:?}"
            );
        }
    }
}

#[test]
fn totals_match_events_across_filters_boundaries_replays_and_deletes() {
    let store = Store::in_memory().unwrap();
    seed(&store);
    compare(&store);
    let db = &store.connection;
    db.execute_batch(
        "INSERT OR IGNORE INTO events(session_id,seq,at,kind,text) VALUES ('one',1,10,'user','');
         UPDATE sessions SET host_id='b',agent='claude' WHERE session_id='one';
         DELETE FROM events WHERE session_id='one' AND seq=2;
         DELETE FROM sessions WHERE session_id='two';",
    )
    .unwrap();
    compare(&store);
    db.execute_batch("BEGIN; DELETE FROM events; ROLLBACK;")
        .unwrap();
    compare(&store);
    db.execute_batch(
        "DELETE FROM events WHERE session_id='one';
        INSERT INTO events(session_id,seq,at,kind,text) VALUES ('one',1,5,'user','');",
    )
    .unwrap();
    compare(&store);
    db.execute_batch("DELETE FROM sessions").unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM activity_days", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn legacy_readers_work_before_and_after_one_time_backfill() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    let store = Store::open(&path).unwrap();
    store
        .connection
        .execute_batch(
            "DROP TRIGGER activity_insert; DROP TRIGGER activity_delete; DROP TABLE activity_days;",
        )
        .unwrap();
    seed(&store);
    drop(store);

    let reader = Store::open_read_only(&path).unwrap().unwrap();
    compare(&reader);
    assert!(!installed(&reader.connection).unwrap());
    let writer = Store::open(&path).unwrap();
    assert!(installed(&reader.connection).unwrap());
    compare(&reader);
    writer
        .connection
        .execute_batch(
            "INSERT INTO events(session_id,seq,at,kind,text) VALUES ('two',100,0,'agent','');",
        )
        .unwrap();
    compare(&reader);
    drop(writer);
    compare(&Store::open(&path).unwrap());
}

#[test]
fn reading_today_does_not_recount_a_busy_session() {
    let store = Store::in_memory().unwrap();
    seed(&store);
    let db = &store.connection;
    db.execute_batch(
        "WITH RECURSIVE seq(n) AS (VALUES(100) UNION ALL SELECT n+1 FROM seq WHERE n < 10099)
         INSERT OR IGNORE INTO events(session_id,seq,at,kind,text)
         SELECT 'one',n,259200000+n,'agent','' FROM seq;",
    )
    .unwrap();
    let steps = |sql| {
        let mut stmt = db.prepare(sql).unwrap();
        let counts = stmt
            .query_row(params![3 * DAY, 3 * DAY + 20000, None::<String>], |row| {
                Ok((row.get::<_, i64>(2)?, row.get::<_, i64>(3)?))
            })
            .unwrap();
        assert_eq!(counts, (1, 10000));
        stmt.get_status(StatementStatus::VmStep)
    };
    assert!(steps(DAILY) * 10 < steps(RAW));
}
