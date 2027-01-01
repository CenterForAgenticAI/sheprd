//! Local screen recordings. Only the local UI and CLI read this file. No
//! pictures or lease credentials are added to history, audit or MCP replies.

use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;
use sheprd_machine_screen::{MAX_STREAM_JPEG_BYTES, validate_jpeg_dimensions};
use std::{path::Path, time::Duration};

pub const FILE_NAME: &str = "machine-recordings.sqlite3";
const MAX_FRAMES: i64 = 12_000;
const MAX_SESSIONS: i64 = 100;
#[cfg(any(target_os = "macos", target_os = "linux", test))]
const MAX_BYTES: i64 = 256 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: String,
    pub machine: String,
    pub agent: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub frames: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub id: i64,
    pub at_ms: u64,
}

fn check(jpeg: &[u8]) -> Result<()> {
    if jpeg.len() > MAX_STREAM_JPEG_BYTES
        || !jpeg.ends_with(&[255, 217])
        || validate_jpeg_dimensions(jpeg, (4096, 4096)).is_none()
    {
        return Err(Error::InvalidRequest("Invalid recording frame".into()));
    }
    Ok(())
}

fn open(path: &Path, flags: OpenFlags) -> Result<Connection> {
    let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON;")?;
    Ok(db)
}

/// Newest activity first. Reading an empty library never creates a database.
pub fn list(path: &Path) -> Result<Vec<Session>> {
    if !path.try_exists()? {
        return Ok(Vec::new());
    }
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare(
        "SELECT session, machine, agent, min(at_ms), max(at_ms), count(*)
         FROM frames GROUP BY session ORDER BY max(id) DESC LIMIT ?1",
    )?;
    let rows = query.query_map([MAX_SESSIONS], |row| {
        Ok(Session {
            id: row.get(0)?,
            machine: row.get(1)?,
            agent: row.get(2)?,
            start_ms: row.get::<_, i64>(3)?.cast_unsigned(),
            end_ms: row.get::<_, i64>(4)?.cast_unsigned(),
            frames: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Freeze the index for playback so eviction cannot silently move the cursor.
pub fn positions(path: &Path, session: &str) -> Result<Vec<Position>> {
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query =
        db.prepare("SELECT id, at_ms FROM frames WHERE session=?1 ORDER BY id LIMIT ?2")?;
    let rows = query.query_map(params![session, MAX_FRAMES], |row| {
        Ok(Position {
            id: row.get(0)?,
            at_ms: row.get::<_, i64>(1)?.cast_unsigned(),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn frame(path: &Path, session: &str, id: i64) -> Result<Vec<u8>> {
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let jpeg: Vec<u8> = db.query_row(
        "SELECT jpeg FROM frames WHERE session=?1 AND id=?2 AND length(jpeg)<=?3",
        params![session, id, MAX_STREAM_JPEG_BYTES as i64],
        |row| row.get(0),
    )?;
    check(&jpeg)?;
    Ok(jpeg)
}

pub fn delete(path: &Path, session: &str) -> Result<()> {
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.execute("DELETE FROM frames WHERE session=?1", [session])?;
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux", test))]
pub(crate) mod writer {
    use super::*;
    use std::fs::OpenOptions;

    pub(crate) struct Writer(Connection);

    impl Writer {
        pub(crate) fn new(path: &Path) -> Result<Self> {
            let mut opts = OpenOptions::new();
            opts.write(true).create(true).truncate(false);
            #[cfg(unix)]
            {
                use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
                opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
                let file = opts.open(path)?;
                file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            }
            #[cfg(not(unix))]
            opts.open(path)?;
            let db = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            db.execute_batch(
                "PRAGMA auto_vacuum=FULL;
                 CREATE TABLE IF NOT EXISTS frames (
                   id INTEGER PRIMARY KEY AUTOINCREMENT,
                   session TEXT NOT NULL, machine TEXT NOT NULL, agent TEXT NOT NULL,
                   at_ms INTEGER NOT NULL, bytes INTEGER NOT NULL, jpeg BLOB NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS by_session ON frames(session,id,at_ms,bytes);",
            )?;
            Ok(Self(db))
        }

        pub(crate) fn save(
            &mut self,
            session: &str,
            machine: &str,
            agent: &str,
            at_ms: u64,
            jpeg: &[u8],
        ) -> Result<()> {
            check(jpeg)?;
            let tx = self.0.transaction()?;
            tx.execute(
                "INSERT INTO frames(session,machine,agent,at_ms,bytes,jpeg)
                        VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    session,
                    machine,
                    agent,
                    at_ms.cast_signed(),
                    jpeg.len() as i64,
                    jpeg
                ],
            )?;
            prune(&tx, MAX_SESSIONS, MAX_FRAMES, MAX_BYTES)?;
            tx.commit()?;
            Ok(())
        }
    }

    pub(super) fn prune(db: &Connection, sessions: i64, frames: i64, bytes: i64) -> Result<()> {
        // Use the covering index to account for storage without reading images.
        db.execute(
            "DELETE FROM frames WHERE session IN
                (SELECT session FROM frames GROUP BY session ORDER BY max(id) DESC LIMIT -1 OFFSET ?1)",
            [sessions],
        )?;
        let (mut count, mut used): (i64, i64) = db.query_row(
            "SELECT count(*),coalesce(sum(bytes),0) FROM frames INDEXED BY by_session",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        while count > frames || used > bytes {
            let size: i64 = db.query_row(
                "DELETE FROM frames WHERE id=(SELECT min(id) FROM frames) RETURNING bytes",
                [],
                |row| row.get(0),
            )?;
            count -= 1;
            used = used.saturating_sub(size);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
