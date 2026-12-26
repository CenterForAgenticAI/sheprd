//! The store's tables, and what each older schema needs to become the next.

use super::{graph, hooks};

pub(crate) const SCHEMA_VERSION: i64 = 9;
/// What each older schema needs to become the next one.
pub(super) const MIGRATIONS: &[(i64, &str)] = &[
    (
        1,
        "ALTER TABLE steps ADD COLUMN terminals TEXT NOT NULL DEFAULT 'herdr';
         ALTER TABLE agents ADD COLUMN terminals TEXT NOT NULL DEFAULT 'herdr';",
    ),
    (
        2,
        "ALTER TABLE agents ADD COLUMN existing INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE agents ADD COLUMN base_input INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE agents ADD COLUMN base_output INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE agents ADD COLUMN base_cache_read INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE agents ADD COLUMN base_cache_write INTEGER NOT NULL DEFAULT 0;
         CREATE TABLE IF NOT EXISTS dispatches (
             script TEXT NOT NULL, kind TEXT NOT NULL, item_key TEXT NOT NULL,
             fingerprint TEXT NOT NULL, pane TEXT, dispatched_at INTEGER NOT NULL,
             PRIMARY KEY (script, kind, item_key, fingerprint));",
    ),
    (
        3,
        "ALTER TABLE runs ADD COLUMN input TEXT;
         ALTER TABLE requests ADD COLUMN input TEXT;",
    ),
    (4, graph::SCHEMA),
    (5, hooks::SCHEMA),
    (6, hooks::PENDING),
    (7, hooks::ABOUT),
    (8, hooks::CLOSED),
];
pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS repos (path TEXT PRIMARY KEY, added_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS approvals (
    path TEXT PRIMARY KEY, hash TEXT NOT NULL, approved_at INTEGER NOT NULL, by TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS switches (
    path TEXT PRIMARY KEY, paused INTEGER NOT NULL DEFAULT 0,
    disabled INTEGER NOT NULL DEFAULT 0, reason TEXT);
CREATE TABLE IF NOT EXISTS scripts (
    path TEXT PRIMARY KEY, name TEXT NOT NULL, repo TEXT, hash TEXT NOT NULL,
    error TEXT, plan TEXT, triggers TEXT, caps TEXT, seen_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS cursors (
    path TEXT NOT NULL, trigger INTEGER NOT NULL, checked INTEGER NOT NULL, fired INTEGER,
    PRIMARY KEY (path, trigger));
CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL, name TEXT NOT NULL,
    trigger INTEGER NOT NULL, trigger_name TEXT, reason TEXT NOT NULL, scheduled INTEGER,
    hash TEXT NOT NULL, started_at INTEGER NOT NULL, finished_at INTEGER,
    state TEXT NOT NULL, detail TEXT, steps INTEGER NOT NULL DEFAULT 0, input TEXT,
    UNIQUE (path, trigger, scheduled));
CREATE INDEX IF NOT EXISTS runs_by_path ON runs (path, id);
CREATE TABLE IF NOT EXISTS steps (
    run INTEGER NOT NULL, position INTEGER NOT NULL, kind TEXT NOT NULL, summary TEXT NOT NULL,
    started_at INTEGER NOT NULL, finished_at INTEGER, state TEXT NOT NULL, exit INTEGER,
    log_tail TEXT NOT NULL DEFAULT '', worktree TEXT, pane TEXT,
    cpu_ms INTEGER, peak_memory INTEGER, terminals TEXT NOT NULL DEFAULT 'herdr',
    PRIMARY KEY (run, position));
CREATE TABLE IF NOT EXISTS agents (
    run INTEGER NOT NULL, position INTEGER NOT NULL, path TEXT NOT NULL, harness TEXT NOT NULL,
    pane TEXT NOT NULL, cwd TEXT NOT NULL, started_at INTEGER NOT NULL, done_at INTEGER,
    input INTEGER, output INTEGER, cache_read INTEGER, cache_write INTEGER,
    cpu_ms INTEGER, peak_memory INTEGER, sampled_at INTEGER,
    terminals TEXT NOT NULL DEFAULT 'herdr',
    existing INTEGER NOT NULL DEFAULT 0,
    base_input INTEGER NOT NULL DEFAULT 0, base_output INTEGER NOT NULL DEFAULT 0,
    base_cache_read INTEGER NOT NULL DEFAULT 0, base_cache_write INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (run, position));
CREATE TABLE IF NOT EXISTS agent_days (
    run INTEGER NOT NULL, position INTEGER NOT NULL, day INTEGER NOT NULL,
    input INTEGER NOT NULL, output INTEGER NOT NULL, cache_read INTEGER NOT NULL,
    cache_write INTEGER NOT NULL, PRIMARY KEY (run, position, day));
CREATE TABLE IF NOT EXISTS requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, path TEXT, argument TEXT,
    created_at INTEGER NOT NULL, taken_at INTEGER, input TEXT);
CREATE TABLE IF NOT EXISTS daemon (
    id INTEGER PRIMARY KEY CHECK (id = 1), pid INTEGER, version TEXT, started_at INTEGER,
    beat_at INTEGER, paused_all INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS dispatches (
    script TEXT NOT NULL, kind TEXT NOT NULL, item_key TEXT NOT NULL,
    fingerprint TEXT NOT NULL, pane TEXT, dispatched_at INTEGER NOT NULL,
    PRIMARY KEY (script, kind, item_key, fingerprint));
";
