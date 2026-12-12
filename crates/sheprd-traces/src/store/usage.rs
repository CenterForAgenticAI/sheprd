//! The `usage` table: one row per model reply, written with the reply's
//! session, and the reads that fold a range of it into a summary.

use crate::{
    Result, Store,
    usage::{
        Speed, Tokens, Usage,
        summary::{self, Machine, Query, Row, SessionRow, Summary},
    },
};
use rusqlite::{Connection, Transaction, params};

/// Schema 4: per-reply usage, and whether a file's cursor has counted it
/// from the file's start. Cursors written before it re-read their file's
/// usage once.
const SCHEMA_V4: &str = "
CREATE TABLE IF NOT EXISTS usage (
    session_id TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    at INTEGER NOT NULL,
    model TEXT NOT NULL,
    speed TEXT NOT NULL,
    input INTEGER NOT NULL,
    cache_write_5m INTEGER NOT NULL,
    cache_write_1h INTEGER NOT NULL,
    cache_read INTEGER NOT NULL,
    output INTEGER NOT NULL,
    reasoning INTEGER NOT NULL,
    PRIMARY KEY (session_id, seq)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS usage_at ON usage(at);
";

pub(crate) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(SCHEMA_V4)?;
    let counted: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('file_cursors') WHERE name = 'counted')",
        [],
        |row| row.get(0),
    )?;
    if !counted {
        tx.execute_batch(
            "ALTER TABLE file_cursors ADD COLUMN counted INTEGER NOT NULL DEFAULT 0;",
        )?;
    }
    Ok(())
}

/// Adds `rows` to `session_id`; a row already kept is left as it is.
pub(crate) fn insert(tx: &Transaction<'_>, session_id: &str, rows: &[Usage]) -> Result<()> {
    let mut insert = tx.prepare_cached(
        "INSERT OR IGNORE INTO usage (session_id, seq, at, model, speed, input,
            cache_write_5m, cache_write_1h, cache_read, output, reasoning)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    for row in rows {
        let t = &row.tokens;
        insert.execute(params![
            session_id,
            row.seq,
            row.at,
            row.model,
            row.speed.as_str(),
            t.input,
            t.cache_write_5m,
            t.cache_write_1h,
            t.cache_read,
            t.output,
            t.reasoning,
        ])?;
    }
    Ok(())
}

pub(crate) fn delete(tx: &Transaction<'_>, session_id: &str) -> Result<()> {
    tx.execute("DELETE FROM usage WHERE session_id = ?1", [session_id])?;
    Ok(())
}

/// `session_id`'s rows from `seq` on, oldest first.
pub(crate) fn usage_on(
    connection: &Connection,
    session_id: &str,
    from: i64,
    limit: usize,
) -> Result<Vec<Usage>> {
    let mut statement = connection.prepare_cached(
        "SELECT seq, at, model, speed, input, cache_write_5m, cache_write_1h, cache_read,
                output, reasoning
         FROM usage WHERE session_id = ?1 AND seq >= ?2 ORDER BY seq LIMIT ?3",
    )?;
    let rows = statement.query_map(params![session_id, from, limit as i64], |row| {
        let speed: String = row.get(3)?;
        Ok(Usage {
            seq: row.get(0)?,
            at: row.get(1)?,
            model: row.get(2)?,
            speed: Speed::parse(&speed),
            tokens: tokens(row, 4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn tokens(row: &rusqlite::Row<'_>, from: usize) -> rusqlite::Result<Tokens> {
    Ok(Tokens {
        input: row.get(from)?,
        cache_write_5m: row.get(from + 1)?,
        cache_write_1h: row.get(from + 2)?,
        cache_read: row.get(from + 3)?,
        output: row.get(from + 4)?,
        reasoning: row.get(from + 5)?,
    })
}

const SUMS: &str = "sum(u.input), sum(u.cache_write_5m), sum(u.cache_write_1h), \
    sum(u.cache_read), sum(u.output), sum(u.reasoning)";

impl Store {
    /// Token usage over `query`'s span, with the span before it for the
    /// change, folded for the Usage screens.
    pub fn usage_summary(&self, query: &Query) -> Result<Summary> {
        let tx = super::read_transaction(&self.connection)?;
        let current = rows(&tx, query)?;
        let previous_query = query.previous();
        let mut previous = summary::totals(&rows(&tx, &previous_query)?);
        previous.sessions = sessions(&tx, &previous_query)?;
        let count = sessions(&tx, query)?;
        let top = heaviest(&tx, query)?;
        let machines = machines(&tx, query)?;
        drop(tx);
        Ok(summary::fold(
            query, &current, previous, count, &top, machines,
        ))
    }
}

fn rows(connection: &Connection, query: &Query) -> Result<Vec<Row>> {
    let mut rows = rows_of(connection, query)?;
    for row in &mut rows {
        row.bucket = query.bucket_of(row.bucket);
    }
    Ok(rows)
}

/// Usage grouped finely enough to fold: by quarter hour (every time zone's
/// midnight falls on one), machine, agent, model, speed, and directory.
/// `bucket` holds the quarter; [`rows`] rounds it to the query's points.
fn rows_of(connection: &Connection, query: &Query) -> Result<Vec<Row>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT (u.at / 900000) * 900000 AS quarter, s.host_id, h.label, s.agent, u.model,
                u.speed, s.cwd, {SUMS}
         FROM usage u JOIN sessions s USING (session_id) JOIN hosts h USING (host_id)
         WHERE u.at >= ?1 AND u.at <= ?2 AND (?3 IS NULL OR s.host_id = ?3)
         GROUP BY quarter, s.host_id, s.agent, u.model, u.speed, s.cwd"
    ))?;
    let rows = statement.query_map(params![query.since, query.until, query.host], |row| {
        let speed: String = row.get(5)?;
        Ok(Row {
            bucket: row.get(0)?,
            host_id: row.get(1)?,
            host: row.get(2)?,
            agent: row.get(3)?,
            model: row.get(4)?,
            speed: Speed::parse(&speed),
            cwd: row.get(6)?,
            tokens: tokens(row, 7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn sessions(connection: &Connection, query: &Query) -> Result<i64> {
    Ok(connection.query_row(
        "SELECT count(DISTINCT u.session_id)
         FROM usage u JOIN sessions s USING (session_id)
         WHERE u.at >= ?1 AND u.at <= ?2 AND (?3 IS NULL OR s.host_id = ?3)",
        params![query.since, query.until, query.host],
        |row| row.get(0),
    )?)
}

/// Each session's use of each model at each speed in the span. Costs need
/// the prices, so [`summary::fold`] prices every session before ranking.
fn heaviest(connection: &Connection, query: &Query) -> Result<Vec<SessionRow>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT s.session_id, s.title, s.agent, h.label, s.cwd, s.started_at, s.updated_at,
                u.model, u.speed, {SUMS}
         FROM usage u JOIN sessions s USING (session_id) JOIN hosts h USING (host_id)
         WHERE u.at >= ?1 AND u.at <= ?2 AND (?3 IS NULL OR s.host_id = ?3)
         GROUP BY s.session_id, u.model, u.speed"
    ))?;
    let rows = statement.query_map(params![query.since, query.until, query.host], |row| {
        let speed: String = row.get(8)?;
        Ok(SessionRow {
            id: row.get(0)?,
            title: row.get(1)?,
            agent: row.get(2)?,
            host: row.get(3)?,
            cwd: row.get(4)?,
            started_at: row.get(5)?,
            updated_at: row.get(6)?,
            model: row.get(7)?,
            speed: Speed::parse(&speed),
            tokens: tokens(row, 9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every machine with usage in the span, whichever one `query` chose.
fn machines(connection: &Connection, query: &Query) -> Result<Vec<Machine>> {
    let mut statement = connection.prepare_cached(
        "SELECT h.host_id, h.label FROM hosts h
         WHERE EXISTS (
            SELECT 1 FROM usage u JOIN sessions s USING (session_id)
            WHERE s.host_id = h.host_id AND u.at >= ?1 AND u.at <= ?2
         )
         ORDER BY h.kind != 'local', h.label",
    )?;
    let rows = statement.query_map(params![query.since, query.until], |row| {
        Ok(Machine {
            id: row.get(0)?,
            label: row.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl Store {
    /// This computer's model replies at or after `since`, oldest first, at
    /// most `limit` of the newest, each with its agent session's own id, for
    /// the credit estimate.
    pub fn local_replies(
        &self,
        since: i64,
        limit: usize,
    ) -> Result<Vec<crate::credit::estimate::Reply>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT at, native_id, model, speed, input, cache_write_5m, cache_write_1h,
                    cache_read, output, reasoning
             FROM (SELECT u.at, s.native_id, u.model, u.speed, u.input, u.cache_write_5m,
                          u.cache_write_1h, u.cache_read, u.output, u.reasoning,
                          u.session_id, u.seq
                   FROM usage u JOIN sessions s USING (session_id) JOIN hosts h USING (host_id)
                   WHERE u.at >= ?1 AND h.kind = 'local'
                   ORDER BY u.at DESC, u.session_id, u.seq DESC LIMIT ?2)
             ORDER BY at, session_id, seq",
        )?;
        let rows = statement.query_map(params![since, limit as i64], |row| {
            let speed: String = row.get(3)?;
            Ok(crate::credit::estimate::Reply {
                at: row.get(0)?,
                session: row.get(1)?,
                model: row.get(2)?,
                speed: Speed::parse(&speed),
                tokens: tokens(row, 4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
