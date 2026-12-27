//! Positions never rewind. Heads and generations outlive the delivery log.
use crate::Result;
use rusqlite::{Connection, Transaction};

pub(super) const MAX_BYTES: i64 = 32 * 1024 * 1024;
pub(super) const MAX_AGE: i64 = 30 * 86400;

pub(super) fn floor(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT floor FROM trace_retention", [], |r| r.get(0))?)
}

/// How much the journal's entries hold.
pub(super) fn bytes(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT bytes FROM trace_retention", [], |r| r.get(0))?)
}

pub(crate) fn maintain(tx: &Transaction<'_>) -> Result<()> {
    let now = tx.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    prune(tx, now, MAX_BYTES)
}

pub(super) fn prune(tx: &Transaction<'_>, now: i64, limit: i64) -> Result<()> {
    let (floor, mut bytes): (i64, i64) =
        tx.query_row("SELECT floor,bytes FROM trace_retention", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    // Drop abandoned recovery pages even if the index has gone quiet.
    // Polling a caught-up stream does not refresh a timestamp or dirty pages.
    tx.execute(
        "DELETE FROM trace_streams WHERE recovering AND key GLOB 'in:*' AND touched<=?1",
        [now - MAX_AGE],
    )?;
    // Include pre-upgrade routes until their first exchange creates a stream.
    let ack: Option<i64> = tx.query_row(
        "SELECT min(position) FROM (
        SELECT CASE WHEN recovering THEN 0 ELSE position END AS position FROM trace_streams UNION ALL
        SELECT sent FROM trace_peers WHERE sent>=?1 AND NOT EXISTS
        (SELECT 1 FROM trace_streams WHERE key='out:'||route))",
        [floor],
        |r| r.get(0),
    )?;
    let mut through = floor;
    let mut query = tx.prepare_cached(
        "SELECT position,created,length(CAST(payload AS BLOB))
        FROM trace_journal ORDER BY position",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let position: i64 = row.get(0)?;
        if position > ack.unwrap_or(0) && bytes <= limit && row.get::<_, i64>(1)? > now - MAX_AGE {
            break;
        }
        bytes -= row.get::<_, i64>(2)?;
        through = position;
    }
    drop(rows);
    if through > floor {
        tx.execute("DELETE FROM trace_journal WHERE position<=?1", [through])?;
        tx.execute("UPDATE trace_retention SET floor=?1", [through])?;
        // Expired pending pages must not keep even a bounded copy per
        // abandoned caller forever. Expire outgoing cursors in wire space
        // before removing the mapping to the physical journal position.
        tx.execute(
            "UPDATE trace_peers SET sent=0 WHERE 'out:'||route IN
            (SELECT key FROM trace_streams WHERE position<?1)",
            [through],
        )?;
        tx.execute("DELETE FROM trace_streams WHERE position<?1", [through])?;
    }
    Ok(())
}

pub(crate) fn reclaim(db: &Connection) {
    // Maintenance after a durable commit must not turn success into a failed
    // exchange. A competing writer can leave the work for the next pass.
    let free_pages = db.query_row("PRAGMA freelist_count", [], |row| row.get::<_, i64>(0));
    if free_pages.is_ok_and(|n| n > 0) {
        let _ = db.execute_batch("PRAGMA incremental_vacuum(64)");
    }
}
