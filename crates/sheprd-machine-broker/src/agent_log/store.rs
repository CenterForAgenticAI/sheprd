//! The agent log's file.

use crate::{Error, Result};
use rusqlite::{Connection, ErrorCode, OptionalExtension as _, Row, params};
use sheprd_machine_broker_client::protocol::{
    AgentLog, LogEntry, LogLevel, LogNote, LogQuery, LogResult, Owner, OwnerContext, OwnerKind,
};
use std::{fs::OpenOptions, path::Path, time::Duration};

const SCHEMA_VERSION: i64 = 1;
const SCHEMA: &str = "
CREATE TABLE entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at_ms INTEGER NOT NULL,
    level INTEGER NOT NULL,
    owner_id TEXT NOT NULL,
    owner_label TEXT NOT NULL,
    owner_kind TEXT NOT NULL,
    project TEXT,
    worktree TEXT,
    sent_from TEXT,
    message TEXT NOT NULL,
    command TEXT,
    host TEXT,
    folder TEXT,
    task TEXT,
    finished_ms INTEGER,
    ok INTEGER,
    exit_code INTEGER,
    report TEXT
);
CREATE INDEX entries_level ON entries (level, id);
";
const COLUMNS: &str = "id, at_ms, level, owner_id, owner_label, owner_kind, project, worktree,
    sent_from, message, command, host, folder, task, finished_ms, ok, exit_code, report";
/// Entries kept of each level. Counted apart, so that no amount of notes
/// pushes out what an agent destroyed. Once a level is full, whoever wrote the
/// most of it loses their oldest, so nobody can push out another's entries.
pub(super) const MAX_ROWS: i64 = 10_000;
const PRUNE_EVERY: u32 = 200;

pub(super) struct Store {
    db: Connection,
    since_prune: u32,
}

impl Store {
    /// Opens or makes the file. A damaged one is set aside, not deleted.
    pub(super) fn open(path: &Path, now_ms: u64) -> Result<Self> {
        let store = match Self::open_file(path) {
            Err(Error::History(rusqlite::Error::SqliteFailure(error, _)))
                if matches!(
                    error.code,
                    ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase
                ) =>
            {
                tracing::warn!("The agent log is damaged; starting a new one");
                std::fs::rename(path, path.with_extension(format!("damaged-{now_ms}")))?;
                for suffix in ["-wal", "-shm"] {
                    let mut name = path.as_os_str().to_owned();
                    name.push(suffix);
                    let _ = std::fs::remove_file(name);
                }
                Self::open_file(path)?
            }
            other => other?,
        };
        store.prune(MAX_ROWS)?;
        Ok(store)
    }

    fn open_file(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        drop(options.open(path)?);
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(2))?;
        db.pragma_update(None, "temp_store", "MEMORY")?;
        // An agent runs its command once this answers, so the entry must
        // outlive a power cut.
        db.pragma_update(None, "synchronous", "FULL")?;
        let _: String = db.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        let transaction = db.transaction()?;
        let found: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if found > SCHEMA_VERSION {
            return Err(Error::Unsupported(
                "the agent log was written by a newer version".into(),
            ));
        }
        if found < 1 {
            transaction.execute_batch(SCHEMA)?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        transaction.commit()?;
        Ok(Self { db, since_prune: 0 })
    }

    pub(super) fn write(&mut self, mut entry: LogEntry) -> Result<LogEntry> {
        let (owner, note) = (&entry.owner, &entry.note);
        let context = owner.context.as_deref();
        self.db
            .prepare_cached(
                "INSERT INTO entries (at_ms, level, owner_id, owner_label, owner_kind, project,
                    worktree, sent_from, message, command, host, folder, task)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            )?
            .execute(params![
                integer(entry.at_ms),
                rank(note.level),
                owner.id,
                owner.label,
                kind_name(owner.kind),
                context.map(|context| context.project.as_str()),
                context.and_then(|context| context.worktree.as_deref()),
                entry.sent_from,
                note.message,
                note.command,
                note.host,
                note.folder,
                note.task,
            ])?;
        entry.id = self.db.last_insert_rowid();
        self.since_prune += 1;
        if self.since_prune >= PRUNE_EVERY {
            self.since_prune = 0;
            // The entry is kept either way.
            if let Err(error) = self.prune(MAX_ROWS) {
                tracing::warn!(%error, "Cannot shorten the agent log");
            }
        }
        Ok(entry)
    }

    pub(super) fn finish(
        &self,
        owner: &Owner,
        id: i64,
        result: &LogResult,
        now_ms: u64,
    ) -> Result<LogEntry> {
        let entry = self
            .db
            .prepare_cached(&format!("SELECT {COLUMNS} FROM entries WHERE id = ?1"))?
            .query_row([id], entry)
            .optional()?
            // The same words for another agent's entry as for none.
            .filter(|entry| entry.owner.id == owner.id)
            .ok_or_else(|| Error::NotFound(format!("log entry {id} of yours")))?;
        if entry.result.is_some() {
            return Err(Error::AlreadyExists(format!(
                "log entry {id} has its result, which stays as it is"
            )));
        }
        self.db
            .prepare_cached(
                "UPDATE entries SET finished_ms = ?2, ok = ?3, exit_code = ?4, report = ?5
                 WHERE id = ?1 AND finished_ms IS NULL",
            )?
            .execute(params![
                id,
                integer(now_ms),
                result.ok,
                result.exit_code,
                result.message
            ])?;
        Ok(LogEntry {
            result: Some(result.clone()),
            finished_ms: Some(now_ms),
            ..entry
        })
    }

    pub(super) fn read(&self, query: LogQuery, limit: usize) -> Result<AgentLog> {
        // One more than asked tells whether any were left out.
        let fetch = i64::try_from(limit).unwrap_or(i64::MAX).saturating_add(1);
        let mut entries = self
            .db
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM entries WHERE at_ms >= ?1 AND level >= ?2 AND id < ?3
                 ORDER BY id DESC LIMIT ?4"
            ))?
            .query_map(
                params![
                    integer(query.since_ms.unwrap_or(0)),
                    query.level.map_or(0, rank),
                    query.before_id.unwrap_or(i64::MAX),
                    fetch
                ],
                entry,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let truncated = entries.len() > limit;
        entries.truncate(limit);
        Ok(AgentLog {
            entries,
            truncated,
            problem: None,
        })
    }

    pub(super) fn prune(&self, keep: i64) -> Result<()> {
        for level in [LogLevel::Info, LogLevel::Change, LogLevel::Destructive] {
            // Every writer's newest entry comes first, then every writer's
            // second newest, and so on, until `keep` are kept.
            self.db.execute(
                "DELETE FROM entries WHERE id IN (
                    SELECT id FROM (
                        SELECT id, ROW_NUMBER() OVER (
                            PARTITION BY owner_id ORDER BY id DESC) AS place
                        FROM entries WHERE level = ?1)
                    ORDER BY place, id DESC LIMIT -1 OFFSET ?2)",
                params![rank(level), keep],
            )?;
        }
        Ok(())
    }
}

fn entry(row: &Row<'_>) -> rusqlite::Result<LogEntry> {
    let context = row
        .get::<_, Option<String>>(6)?
        .map(|project| {
            Ok::<_, rusqlite::Error>(Box::new(OwnerContext {
                project,
                worktree: row.get(7)?,
            }))
        })
        .transpose()?;
    let result = row
        .get::<_, Option<bool>>(15)?
        .map(|ok| {
            Ok::<_, rusqlite::Error>(LogResult {
                ok,
                exit_code: row.get(16)?,
                message: row.get(17)?,
            })
        })
        .transpose()?;
    Ok(LogEntry {
        id: row.get(0)?,
        at_ms: unsigned(row.get(1)?),
        owner: Owner {
            id: row.get(3)?,
            label: row.get(4)?,
            kind: match row.get::<_, String>(5)?.as_str() {
                "human" => OwnerKind::Human,
                "agent" => OwnerKind::Agent,
                _ => OwnerKind::Automation,
            },
            context,
        },
        sent_from: row.get(8)?,
        note: LogNote {
            level: match row.get(2)? {
                0 => LogLevel::Info,
                1 => LogLevel::Change,
                _ => LogLevel::Destructive,
            },
            message: row.get(9)?,
            command: row.get(10)?,
            host: row.get(11)?,
            folder: row.get(12)?,
            task: row.get(13)?,
        },
        result,
        finished_ms: row.get::<_, Option<i64>>(14)?.map(unsigned),
    })
}

const fn rank(level: LogLevel) -> i64 {
    match level {
        LogLevel::Info => 0,
        LogLevel::Change => 1,
        LogLevel::Destructive => 2,
    }
}

const fn kind_name(kind: OwnerKind) -> &'static str {
    match kind {
        OwnerKind::Human => "human",
        OwnerKind::Agent => "agent",
        OwnerKind::Automation => "automation",
    }
}

fn integer(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}
