//! Short-term memory of what the person started: the first prompt of each
//! new chat on this host, with the repository and branch it ran in, kept a
//! day. Chats started close together are often one piece of work split
//! across spaces, so a new chat's first note lists the recent ones
//! (`sheprd-acp`), and `sheprd memory recent` prints them.
//!
//! One host-wide file, `recent.sqlite3` in the state directory, rather than
//! a table of each repository's memory: related work may span repositories,
//! and a new table there would raise that schema's version. Prompts are the
//! person's words but reach other agents' prompts, so each is cut, flattened,
//! checked like a memory entry, and quoted when shown.
use crate::{Result, model::cut, safety, store::enable_wal};
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior, params};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const FILE: &str = "recent.sqlite3";
/// How long a start is kept, in seconds.
pub const KEEP_SECONDS: i64 = 24 * 60 * 60;
/// The most starts kept.
const MAX_STARTS: i64 = 200;
/// The longest prompt kept, in characters.
pub const MAX_PROMPT: usize = 300;
const SCHEMA_VERSION: i64 = 1;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS starts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at INTEGER NOT NULL,
    folder TEXT NOT NULL,
    place TEXT NOT NULL,
    branch TEXT,
    prompt TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS starts_created ON starts(created_at);
";

/// The host's file of recent starts, or `None` without a state directory.
pub fn recent_path() -> Option<PathBuf> {
    Some(recent_path_in(&sheprd_client::local_path::state_dir()?))
}

/// The file of recent starts under the state directory `state`.
pub fn recent_path_in(state: &Path) -> PathBuf {
    state.join(FILE)
}

/// Where a chat runs, for its start's line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place<'a> {
    /// The chat's working directory.
    pub folder: &'a str,
    /// The repository's name, or the folder's when not in one.
    pub name: &'a str,
    pub branch: Option<&'a str>,
}

/// One chat the person started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Start {
    pub id: i64,
    /// Unix seconds.
    pub created: i64,
    pub folder: String,
    /// The repository's name, or the folder's when not in one.
    pub place: String,
    pub branch: Option<String>,
    pub prompt: String,
}

impl Start {
    /// One line at `now`: how long ago, where, and the quoted prompt. The
    /// place, branch, and prompt are quoted with Rust's escaping, as
    /// [`crate::Entry::line`] quotes entries.
    pub fn line(&self, now: i64) -> String {
        let minutes = (now - self.created).max(0) / 60;
        let ago = match minutes {
            0 => "just now".to_owned(),
            1..=59 => format!("{minutes} min ago"),
            _ => format!("{} h {} min ago", minutes / 60, minutes % 60),
        };
        let mut line = format!("- {ago}, in {:?}", self.place);
        if let Some(branch) = &self.branch {
            line.push_str(&format!(" on {branch:?}"));
        }
        line.push_str(&format!(": {:?}", self.prompt));
        line
    }
}

/// The host's recent starts, open.
#[derive(Debug)]
pub struct Recent {
    connection: Connection,
}

impl Recent {
    /// Opens `path`, creating the private file when missing.
    pub fn open(path: &Path) -> Result<Self> {
        sheprd_client::private_file::prepare(path)?;
        let mut connection = Connection::open(path)?;
        sheprd_client::profile_sql!(connection, "recent", false);
        enable_wal(&connection)?;
        Self::with(connection)
    }

    /// Opens an existing file strictly read-only, without creating it,
    /// migrating it, or taking a write lock, so a listing never waits for a
    /// writer. `Ok(None)` when it does not exist or was never migrated.
    pub fn open_read_only(path: &Path) -> Result<Option<Self>> {
        if !sheprd_client::private_file::check_existing(path)? {
            return Ok(None);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut connection = Connection::open_with_flags(path, flags)?;
        sheprd_client::profile_sql!(connection, "recent", true);
        connection.busy_timeout(BUSY_TIMEOUT)?;
        connection.pragma_update(None, "query_only", "ON")?;
        let found: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if found > SCHEMA_VERSION {
            return Err(crate::Error::NewerSchema {
                found,
                known: SCHEMA_VERSION,
            });
        }
        Ok((found == SCHEMA_VERSION).then_some(Self { connection }))
    }

    #[cfg(test)]
    pub(crate) fn connection_for_test(&self) -> &Connection {
        &self.connection
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(mut connection: Connection) -> Result<Self> {
        connection.busy_timeout(BUSY_TIMEOUT)?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        // Only a file not yet migrated takes the write lock to migrate.
        let found: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if found == SCHEMA_VERSION {
            return Ok(Self { connection });
        }
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let found: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if found > SCHEMA_VERSION {
            return Err(crate::Error::NewerSchema {
                found,
                known: SCHEMA_VERSION,
            });
        }
        if found < SCHEMA_VERSION {
            transaction.execute_batch(SCHEMA_V1)?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        transaction.commit()?;
        Ok(Self { connection })
    }

    /// Keeps `prompt`, started at `place` at `now` (Unix seconds), flattened
    /// and cut to [`MAX_PROMPT`] characters, and drops starts older than
    /// [`KEEP_SECONDS`] or beyond the most kept. Returns whether it was
    /// kept: an empty prompt, or one memory would refuse, is not.
    pub fn record(&mut self, place: &Place<'_>, prompt: &str, now: i64) -> Result<bool> {
        // Checked whole, before the cut could split a credential into a
        // fragment too short to recognize.
        let flat: Vec<&str> = prompt.split_whitespace().collect();
        let flat = flat.join(" ");
        if flat.is_empty()
            || safety::check(&flat).is_err()
            || safety::check(place.name).is_err()
            || place
                .branch
                .is_some_and(|branch| safety::check(branch).is_err())
        {
            return Ok(false);
        }
        let prompt = cut(&flat, MAX_PROMPT);
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO starts (created_at, folder, place, branch, prompt) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now, place.folder, place.name, place.branch, prompt],
        )?;
        prune(&transaction, now)?;
        transaction.commit()?;
        Ok(true)
    }

    /// Drops starts older than [`KEEP_SECONDS`] at `now`, or beyond the
    /// most kept, so a day-old prompt goes the next time a chat opens the
    /// file even when no new start is kept.
    pub fn prune(&mut self, now: i64) -> Result<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        prune(&transaction, now)?;
        transaction.commit()?;
        Ok(())
    }

    /// At most `limit` starts made at or after `since`, newest first.
    pub fn since(&self, since: i64, limit: usize) -> Result<Vec<Start>> {
        let mut statement = self.connection.prepare(
            "SELECT id, created_at, folder, place, branch, prompt FROM starts \
             WHERE created_at >= ?1 ORDER BY created_at DESC, id DESC LIMIT ?2",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = statement.query_map(params![since, limit], |row| {
            Ok(Start {
                id: row.get(0)?,
                created: row.get(1)?,
                folder: row.get(2)?,
                place: row.get(3)?,
                branch: row.get(4)?,
                prompt: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn prune(transaction: &Transaction<'_>, now: i64) -> Result<()> {
    transaction.execute(
        "DELETE FROM starts WHERE created_at < ?1 OR id NOT IN \
         (SELECT id FROM starts ORDER BY created_at DESC, id DESC LIMIT ?2)",
        params![now - KEEP_SECONDS, MAX_STARTS],
    )?;
    Ok(())
}
