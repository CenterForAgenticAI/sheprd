//! Returns disk space an older version left in the index: pages it freed but
//! kept in the file, and a write-ahead log that once held the whole index.
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// What a rebuild leaves free beside the space it uses.
const SPARE: u64 = 1024 * 1024 * 1024;
/// The least empty space worth a rebuild. Incremental passes return less.
const EMPTY: u64 = 256 * 1024 * 1024;
/// The size a write-ahead log is cut back to once its contents are saved.
/// Above what a checkpoint is due at, so ordinary use reuses the file.
pub(super) const WAL_LIMIT: u64 = 64 * 1024 * 1024;

/// Shrinks the file when enough of it is empty, then the log beside it.
///
/// The index works without it, so a rebuild that does not fit or fails is
/// left for the next writable open instead of keeping Traces from opening.
pub(super) fn run(connection: &Connection) {
    rebuild(connection, EMPTY);
    let oversized = connection
        .path()
        .filter(|path| !path.is_empty())
        .and_then(|path| std::fs::metadata(log(path)).ok())
        .is_some_and(|log| log.len() > WAL_LIMIT);
    if oversized {
        truncate(connection);
    }
}

fn log(path: &str) -> PathBuf {
    PathBuf::from(format!("{path}-wal"))
}

fn truncate(connection: &Connection) {
    let _ = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
}

fn rebuild(connection: &Connection, least: u64) {
    let pragma = |name: &str| {
        connection
            .pragma_query_value(None, name, |row| row.get::<_, i64>(0))
            .ok()
            .and_then(|value| u64::try_from(value).ok())
    };
    let (Some(mode), Some(pages), Some(free), Some(size)) = (
        pragma("auto_vacuum"),
        pragma("page_count"),
        pragma("freelist_count"),
        pragma("page_size"),
    ) else {
        return;
    };
    // Without a rebuild, an index from before incremental vacuum never
    // shrinks, and one with this much empty space takes weeks to.
    if mode != 0 && !worthwhile(pages, free, size, least) {
        return;
    }
    let live = pages.saturating_sub(free).saturating_mul(size);
    let room = connection.path().map(Path::new).and_then(available);
    if !fits(live, room) {
        tracing::warn!(
            live,
            room,
            "not enough free disk space to shrink the Traces index"
        );
        return;
    }
    // The copy is as large as the index, too much to hold in memory.
    let rebuilt =
        connection.execute_batch("PRAGMA temp_store=FILE; PRAGMA auto_vacuum=INCREMENTAL; VACUUM;");
    if let Err(error) = rebuilt {
        tracing::warn!(%error, "could not shrink the Traces index");
    }
    let _ = connection.pragma_update(None, "temp_store", "MEMORY");
    // The write-ahead log now holds the whole index too.
    truncate(connection);
}

/// Whether at least `least` bytes and a quarter of the file are empty.
fn worthwhile(pages: u64, free: u64, size: u64, least: u64) -> bool {
    free.saturating_mul(size) >= least && free.saturating_mul(4) >= pages
}

/// Whether a rebuild of `live` bytes fits in `room`: it writes them to a
/// temporary file, then to the write-ahead log. An unknown `room` is tried,
/// since SQLite rolls back when the disk fills.
fn fits(live: u64, room: Option<u64>) -> bool {
    room.is_none_or(|room| live.saturating_mul(2).saturating_add(SPARE) <= room)
}

#[cfg(unix)]
fn available(path: &Path) -> Option<u64> {
    let volume = rustix::fs::statvfs(path.parent()?).ok()?;
    Some(volume.f_bavail.saturating_mul(volume.f_frsize))
}

#[cfg(not(unix))]
fn available(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::{SPARE, WAL_LIMIT, fits, log, rebuild, worthwhile};
    use crate::Store;
    use rusqlite::Connection;

    #[test]
    fn a_rebuild_needs_room_for_two_copies_and_some_spare() {
        assert!(fits(10, Some(SPARE + 20)));
        assert!(!fits(10, Some(SPARE + 19)));
        assert!(!fits(u64::MAX, Some(u64::MAX - 1)));
        assert!(fits(u64::MAX, None));
    }

    #[test]
    fn only_a_file_with_much_empty_space_is_rebuilt() {
        assert!(worthwhile(400, 100, 4096, 100 * 4096));
        assert!(!worthwhile(401, 100, 4096, 100 * 4096));
        assert!(!worthwhile(400, 100, 4096, 100 * 4096 + 1));
    }

    fn filler(connection: &Connection, bytes: u64) {
        connection
            .execute_batch(&format!(
                "CREATE TABLE filler(data BLOB); INSERT INTO filler VALUES(zeroblob({bytes}));"
            ))
            .unwrap();
    }

    #[test]
    fn an_upgraded_index_gives_back_its_empty_space() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("private/db");
        let store = Store::open(&path).unwrap();
        let pages = || -> i64 {
            store
                .connection
                .query_row("PRAGMA page_count", [], |row| row.get(0))
                .unwrap()
        };
        let before = pages();
        filler(&store.connection, 8 << 20);
        store.connection.execute_batch("DROP TABLE filler").unwrap();
        assert!(pages() > before + 1000);
        rebuild(&store.connection, 16 << 20);
        assert!(pages() > before + 1000);
        rebuild(&store.connection, 1 << 20);
        assert!(pages() <= before);
        assert_eq!(store.sessions(None, 1).unwrap().len(), 0);
    }

    #[test]
    fn opening_cuts_back_an_oversized_log_and_writes_keep_it_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("private/db");
        let log = log(path.to_str().unwrap());
        let size = || std::fs::metadata(&log).map_or(0, |log| log.len());
        let first = Store::open(&path).unwrap();
        filler(&first.connection, WAL_LIMIT + (8 << 20));
        assert!(size() > WAL_LIMIT);
        let second = Store::open(&path).unwrap();
        assert!(size() <= WAL_LIMIT);

        // A log that outgrows the limit later is cut back by the first
        // write after its contents are saved.
        second
            .connection
            .execute_batch("UPDATE filler SET data=randomblob(length(data))")
            .unwrap();
        assert!(size() > WAL_LIMIT);
        second.wal_checkpoint_passive().unwrap();
        second
            .connection
            .execute_batch("CREATE TABLE after(id INTEGER)")
            .unwrap();
        assert!(size() <= WAL_LIMIT);
    }

    #[test]
    fn tidying_upgrades_an_index_but_never_creates_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("private/db");
        Store::tidy(&path).unwrap();
        assert!(!path.exists());
        drop(Store::open(&path).unwrap());
        let db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA auto_vacuum=NONE; PRAGMA journal_mode=DELETE; VACUUM;")
            .unwrap();
        drop(db);
        Store::tidy(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        let mode: i64 = db
            .query_row("PRAGMA auto_vacuum", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, 2);
    }

    #[test]
    fn a_watcher_outlasts_another_process_holding_the_index() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("traces/traces.sqlite3");
        let store = Store::open(&path).unwrap();
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        store
            .connection
            .busy_timeout(std::time::Duration::ZERO)
            .unwrap();
        let write = || store.connection.execute_batch("BEGIN IMMEDIATE; COMMIT;");
        let error = crate::Error::from(write().unwrap_err());
        assert!(error.is_busy());
        assert!(!crate::Error::WriterStopped.is_busy());

        let mut tries = 0;
        let control = crate::WatchControl::default();
        control
            .while_busy(|| {
                tries += 1;
                if tries == 2 {
                    other.execute_batch("COMMIT").unwrap();
                }
                Ok(write()?)
            })
            .unwrap();
        assert_eq!(tries, 2);

        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let stopped = control.while_busy(|| {
            control.shutdown();
            Ok(write()?)
        });
        assert!(stopped.unwrap_err().is_busy());
    }
}
