//! The one full rebuild an index made before incremental vacuum needs, so the
//! file can shrink.
use rusqlite::Connection;
use std::path::Path;

/// What a rebuild leaves free beside the space it uses.
const SPARE: u64 = 1024 * 1024 * 1024;

/// Rebuilds the file so later passes can return free pages to the disk.
///
/// The index works without it, so a rebuild that does not fit or fails is
/// left for the next writable open instead of keeping Traces from opening.
pub(super) fn run(connection: &Connection) {
    let pragma = |name: &str| connection.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
    if !pragma("auto_vacuum").is_ok_and(|mode| mode == 0) {
        return;
    }
    let (Ok(pages), Ok(free), Ok(size)) = (
        pragma("page_count"),
        pragma("freelist_count"),
        pragma("page_size"),
    ) else {
        return;
    };
    let live = u64::try_from((pages - free).max(0).saturating_mul(size)).unwrap_or(u64::MAX);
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
    let _ = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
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
mod tests {
    use super::{SPARE, fits};

    #[test]
    fn a_rebuild_needs_room_for_two_copies_and_some_spare() {
        assert!(fits(10, Some(SPARE + 20)));
        assert!(!fits(10, Some(SPARE + 19)));
        assert!(!fits(u64::MAX, Some(u64::MAX - 1)));
        assert!(fits(u64::MAX, None));
    }
}
