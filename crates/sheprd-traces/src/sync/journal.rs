//! Protocol-3 records with immutable metadata and references into the live
//! generation. Preserve exceptional records that no longer match the index.
use super::{BATCH_BYTES, Error, Record, retention};
use crate::{Event, Result, store::event};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "
CREATE TABLE trace_journal (
    position INTEGER PRIMARY KEY AUTOINCREMENT, origin TEXT NOT NULL,
    sequence INTEGER NOT NULL, payload TEXT NOT NULL, session_id TEXT,
    created INTEGER NOT NULL, UNIQUE(origin, sequence)
);
CREATE INDEX trace_refs ON trace_journal(session_id) WHERE session_id IS NOT NULL;
CREATE TABLE trace_retention (
    id INTEGER PRIMARY KEY CHECK(id=1), floor INTEGER NOT NULL, bytes INTEGER NOT NULL, witness TEXT
);
INSERT INTO trace_retention VALUES(1,0,0,NULL);
CREATE TRIGGER trace_first_session AFTER INSERT ON trace_versions BEGIN
    UPDATE trace_retention SET witness=NULL WHERE witness IS NOT NULL; END;
CREATE TRIGGER trace_add AFTER INSERT ON trace_journal BEGIN
    UPDATE trace_retention SET bytes=bytes+length(CAST(new.payload AS BLOB)); END;
CREATE TRIGGER trace_remove AFTER DELETE ON trace_journal BEGIN
    UPDATE trace_retention SET bytes=bytes-length(CAST(old.payload AS BLOB)); END;
CREATE TRIGGER trace_freeze AFTER UPDATE OF payload ON trace_journal BEGIN
    UPDATE trace_retention SET bytes=bytes+length(CAST(new.payload AS BLOB))-length(CAST(old.payload AS BLOB)); END;
CREATE TABLE trace_streams (
    key TEXT PRIMARY KEY, ack INTEGER NOT NULL, offered INTEGER NOT NULL,
    position INTEGER NOT NULL, recovering INTEGER NOT NULL, touched INTEGER NOT NULL, stream TEXT NOT NULL
) WITHOUT ROWID;
";

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Entry {
    #[serde(flatten)]
    record: Record,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range: Option<Vec<i64>>,
}

// Session-file offsets reserve room for multiple events per source line.
// Keep exact keys in the range: intervening rows may arrive on another path.
fn events(db: &Connection, id: &str, seqs: &[i64]) -> Result<Vec<Event>> {
    if seqs.len() > super::MAX_EVENTS {
        return Err(Error::Limit.into());
    }
    let mut query = db.prepare_cached(
        "SELECT seq,at,kind,tool,text FROM events
        WHERE session_id=?1 AND seq IN (SELECT value FROM json_each(?2)) ORDER BY seq",
    )?;
    let rows = query.query_map(
        params![id, serde_json::to_string(seqs).map_err(Error::Json)?],
        event,
    )?;
    let mut result = Vec::with_capacity(seqs.len());
    for row in rows {
        result.extend(row?)
    }
    Ok(result)
}

impl Entry {
    pub(super) fn frozen(record: Record) -> Self {
        Self {
            record,
            range: None,
        }
    }
    pub(super) fn new(db: &Connection, mut record: Record) -> Result<Self> {
        if serde_json::to_vec(&record).map_err(Error::Json)?.len() > BATCH_BYTES {
            return Err(Error::Limit.into());
        }
        // Older generations and records ignored because this host owns
        // the file must still round-trip byte-for-byte.
        let mut range = None;
        if !record.events.is_empty() {
            let seqs = record.events.iter().map(|e| e.seq).collect::<Vec<_>>();
            if events(db, &record.session.id, &seqs)? == record.events {
                range = Some(seqs);
                record.events = Vec::new();
            }
        }
        Ok(Self { record, range })
    }

    pub(super) fn read(self, db: &Connection) -> Result<Record> {
        let mut record = self.record;
        if let Some(seqs) = self.range {
            record.events = events(db, &record.session.id, &seqs)?;
            if record.events.iter().map(|e| e.seq).ne(seqs) {
                return Err(Error::Gap.into());
            }
        }
        Ok(record.without_nul())
    }

    pub(super) fn references(&self, id: &str) -> bool {
        self.range.is_some() && self.record.session.id == id
    }
}

fn decode(db: &Connection, payload: &str) -> Result<Record> {
    serde_json::from_str::<Entry>(payload)
        .map_err(Error::Json)?
        .read(db)
}

pub(super) fn insert(tx: &Transaction<'_>, record: Record, position: Option<i64>) -> Result<()> {
    let entry = Entry::new(tx, record)?;
    let r = &entry.record;
    let payload = serde_json::to_string(&entry).map_err(Error::Json)?;
    tx.execute(
        "INSERT INTO trace_journal(position,origin,sequence,payload,session_id,created)
         VALUES (?1,?2,?3,?4,?5,unixepoch())",
        params![
            position,
            r.origin,
            r.sequence,
            payload,
            entry.range.map(|_| &r.session.id)
        ],
    )?;
    Ok(())
}

// Replace references before deleting the underlying rows, including while
// sharing is paused. Only retained records pay for the old text.
pub(crate) fn freeze(tx: &Transaction<'_>, id: &str) -> Result<()> {
    loop {
        let row: Option<(i64, String)> = tx
            .query_row(
                "SELECT position,payload FROM trace_journal WHERE session_id=?1 LIMIT 1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((position, payload)) = row else {
            break;
        };
        let record = decode(tx, &payload)?;
        tx.execute(
            "UPDATE trace_journal SET payload=?1,session_id=NULL WHERE position=?2",
            params![
                serde_json::to_string(&record).map_err(Error::Json)?,
                position
            ],
        )?;
    }
    super::snapshot::freeze(tx, id)
}

pub(super) fn lookup(db: &Connection, origin: &str, sequence: i64) -> Result<Option<Record>> {
    let payload: Option<String> = db
        .query_row(
            "SELECT payload FROM trace_journal WHERE origin=?1 AND sequence=?2",
            params![origin, sequence],
            |row| row.get(0),
        )
        .optional()?;
    payload.map(|s| decode(db, &s)).transpose()
}

pub(super) fn at(db: &Connection, position: i64) -> Result<Record> {
    let payload: String = db.query_row(
        "SELECT payload FROM trace_journal WHERE position=?1",
        [position],
        |row| row.get(0),
    )?;
    decode(db, &payload)
}

/// Moves the old journal to references, keeping only the newest entries that
/// [`retention::MAX_BYTES`] would.
pub(crate) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    migrate_within(tx, retention::MAX_BYTES)
}

/// An old journal repeats every event's text and can hold tens of gigabytes,
/// so entries past `limit` are dropped unread rather than converted first and
/// pruned after. Peers behind the kept ones recover from a snapshot, as they
/// do whenever entries expire.
pub(super) fn migrate_within(tx: &Transaction<'_>, limit: i64) -> Result<()> {
    tx.execute_batch("ALTER TABLE trace_journal RENAME TO trace_legacy;")?;
    tx.execute_batch(SCHEMA)?;
    let (first, last, count): (i64, i64, i64) = tx.query_row(
        "SELECT ifnull((SELECT min(position) FROM trace_legacy),1),
            ifnull((SELECT max(position) FROM trace_legacy),0),
            (SELECT count(*) FROM trace_legacy)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if first != 1 || last != count {
        return Err(Error::Gap.into());
    }
    let mut query = tx.prepare(
        "SELECT position,origin,sequence,payload FROM trace_legacy ORDER BY position DESC",
    )?;
    let mut rows = query.query([])?;
    let mut floor = last;
    while let Some(row) = rows.next()? {
        let position: i64 = row.get(0)?;
        let record: Record =
            serde_json::from_str(&row.get::<_, String>(3)?).map_err(Error::Json)?;
        if record.origin != row.get::<_, String>(1)? || record.sequence != row.get::<_, i64>(2)? {
            return Err(Error::Gap.into());
        }
        insert(tx, record, Some(position))?;
        floor = position - 1;
        // The entry that crosses the limit is left for the pruning that
        // follows every migration.
        if retention::bytes(tx)? > limit {
            break;
        }
    }
    drop(rows);
    drop(query);
    tx.execute("UPDATE trace_retention SET floor=?1", [floor])?;
    tx.execute_batch("DROP TABLE trace_legacy;")?;
    Ok(())
}
