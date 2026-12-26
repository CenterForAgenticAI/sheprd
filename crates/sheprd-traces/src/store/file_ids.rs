//! File IDs beside the cursors, for systems whose `ident` can repeat. The
//! table is made when first needed and left out of the schema version, so an
//! older Sheprd sharing the index goes on as before.
use crate::Result;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

const TABLE: &str = "
CREATE TABLE IF NOT EXISTS file_ids (
    host_id TEXT NOT NULL,
    path TEXT NOT NULL,
    ident TEXT NOT NULL,
    file_id TEXT NOT NULL,
    PRIMARY KEY (host_id, path)
);
";

/// The ID saved with the cursor that has `ident`. One saved with another
/// ident is out of date: an older Sheprd has read a new file since.
pub(super) fn read(
    connection: &Connection,
    host_id: &str,
    path: &str,
    ident: &str,
) -> Result<Option<String>> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'file_ids')",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    Ok(connection
        .prepare_cached(
            "SELECT file_id FROM file_ids WHERE host_id = ?1 AND path = ?2 AND ident = ?3",
        )?
        .query_row(params![host_id, path, ident], |row| row.get(0))
        .optional()?)
}

/// Writes nothing when the ID is already saved, as it is on most appends.
pub(super) fn save(
    transaction: &Transaction<'_>,
    host_id: &str,
    path: &str,
    ident: &str,
    file_id: &str,
) -> Result<()> {
    transaction.execute_batch(TABLE)?;
    transaction
        .prepare_cached(
            "INSERT INTO file_ids (host_id, path, ident, file_id) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(host_id, path) DO UPDATE SET ident = ?3, file_id = ?4
             WHERE ident != ?3 OR file_id != ?4",
        )?
        .execute(params![host_id, path, ident, file_id])?;
    Ok(())
}
