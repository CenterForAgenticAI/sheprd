use super::*;
use sheprd_automation::report::{RunInput, Terminals};

/// The tables an older daemon wrote that this change touches.
const SCHEMA_1: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
INSERT INTO meta (key, value) VALUES ('schema', '1');
CREATE TABLE steps (
    run INTEGER NOT NULL, position INTEGER NOT NULL, kind TEXT NOT NULL, summary TEXT NOT NULL,
    started_at INTEGER NOT NULL, finished_at INTEGER, state TEXT NOT NULL, exit INTEGER,
    log_tail TEXT NOT NULL DEFAULT '', worktree TEXT, pane TEXT,
    cpu_ms INTEGER, peak_memory INTEGER, PRIMARY KEY (run, position));
CREATE TABLE agents (
    run INTEGER NOT NULL, position INTEGER NOT NULL, path TEXT NOT NULL, harness TEXT NOT NULL,
    pane TEXT NOT NULL, cwd TEXT NOT NULL, started_at INTEGER NOT NULL, done_at INTEGER,
    input INTEGER, output INTEGER, cache_read INTEGER, cache_write INTEGER,
    cpu_ms INTEGER, peak_memory INTEGER, sampled_at INTEGER, PRIMARY KEY (run, position));
INSERT INTO agents (run, position, path, harness, pane, cwd, started_at)
    VALUES (1, 1, '/a.luau', 'claude', 'w1p1', '/tmp', 5);
CREATE TABLE runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL, name TEXT NOT NULL,
    trigger INTEGER NOT NULL, trigger_name TEXT, reason TEXT NOT NULL, scheduled INTEGER,
    hash TEXT NOT NULL, started_at INTEGER NOT NULL, finished_at INTEGER,
    state TEXT NOT NULL, detail TEXT, steps INTEGER NOT NULL DEFAULT 0,
    UNIQUE (path, trigger, scheduled));
INSERT INTO runs (path, name, trigger, reason, hash, started_at, state)
    VALUES ('/a.luau', 'a', 0, 'manual', 'h', 5, 'completed');
CREATE TABLE requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, path TEXT, argument TEXT,
    created_at INTEGER NOT NULL, taken_at INTEGER);
";

#[test]
fn an_older_database_keeps_its_agents_as_herdr_1_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute_batch(SCHEMA_1)
        .unwrap();
    let store = Store::open(&path).unwrap();
    let agents = store.agents(false).unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].terminals, Terminals::Herdr);
    let runs = store.runs(None, 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].input, None);
    store
        .push_request(
            &RequestKind::RunNow {
                path: "/a.luau".to_owned(),
                trigger: None,
                input: Some(RunInput::spaces(["w1".to_owned(), "w2".to_owned()])),
            },
            6,
        )
        .unwrap();
    assert_eq!(
        store.take_requests(7).unwrap()[0].kind,
        RequestKind::RunNow {
            path: "/a.luau".to_owned(),
            trigger: None,
            input: Some(RunInput::spaces(["w1".to_owned(), "w2".to_owned()])),
        }
    );
    // Opening again finds it current.
    drop(store);
    Store::open(&path).unwrap();
}

#[test]
fn a_herdr_core_agent_reads_back_as_one() {
    let (_dir, store) = store();
    store
        .add_agent(&AgentRow {
            run: 1,
            position: 2,
            path: "/a.luau".to_owned(),
            harness: "claude".to_owned(),
            pane: "t7".to_owned(),
            cwd: "/tmp".to_owned(),
            started_at: 5,
            terminals: Terminals::HerdrCore,
            ..AgentRow::default()
        })
        .unwrap();
    assert_eq!(
        store.agents(false).unwrap()[0].terminals,
        Terminals::HerdrCore
    );
}

#[test]
fn a_database_another_process_already_upgraded_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute_batch(SCHEMA_1)
        .unwrap();
    // Both read version 1 before either took the lock.
    let first = Connection::open(&path).unwrap();
    let second = Connection::open(&path).unwrap();
    migrate(&first).unwrap();
    migrate(&second).unwrap();
    drop((first, second));
    assert_eq!(Store::open(&path).unwrap().agents(false).unwrap().len(), 1);
}

#[test]
fn upgraded_store_supports_dispatch_deduplication() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute_batch(SCHEMA_1)
        .unwrap();
    let store = Store::open(&path).unwrap();
    assert!(
        !store
            .has_dispatch(
                "/repo/.herdr/automations/pr.luau",
                "pr_agents",
                "pr:42",
                "sha1"
            )
            .unwrap()
    );
    store
        .record_dispatch(
            "/repo/.herdr/automations/pr.luau",
            "pr_agents",
            "pr:42",
            "sha1",
            Some("w1:p1"),
            100,
        )
        .unwrap();
    assert!(
        store
            .has_dispatch(
                "/repo/.herdr/automations/pr.luau",
                "pr_agents",
                "pr:42",
                "sha1"
            )
            .unwrap()
    );
    assert!(
        !store
            .has_dispatch(
                "/repo/.herdr/automations/pr.luau",
                "pr_agents",
                "pr:42",
                "sha2"
            )
            .unwrap()
    );
}

#[test]
fn a_schema_6_hook_keeps_its_token_and_its_deliveries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    let store = Store::open(&path).unwrap();
    let hook = store.hook("/a.luau", "main-ci", 1).unwrap();
    drop(store);
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "ALTER TABLE hooks DROP COLUMN github_pending;
             ALTER TABLE hook_deliveries DROP COLUMN action;
             ALTER TABLE hook_deliveries DROP COLUMN branch;
             ALTER TABLE hook_deliveries DROP COLUMN missed;
             ALTER TABLE hook_deliveries DROP COLUMN found;
             DROP INDEX runs_by_webhook;
             DROP INDEX agents_by_pane;
             ALTER TABLE agents DROP COLUMN closed;
             ALTER TABLE runs DROP COLUMN hook;
             INSERT INTO hook_deliveries
                 (path, name, delivery, event, size, received_at, status, outcome)
                 VALUES ('/a.luau', 'main-ci', 'd1', 'push', 9, 5, 202, 'fired');
             UPDATE meta SET value = '6' WHERE key = 'schema';",
        )
        .unwrap();
    let store = Store::open(&path).unwrap();
    assert_eq!(store.hooks().unwrap(), [hook]);
    // A delivery from before says nothing of what it was about.
    let kept = store.deliveries("/a.luau", "main-ci", 10).unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].delivery, "d1");
    assert_eq!(kept[0].about, Default::default());
}
