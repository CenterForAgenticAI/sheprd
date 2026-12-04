//! When a checkout was last touched, for dimming dormant Spaces rows.
//!
//! A commit date is a cheap signal that survives restarts; a project that
//! never commits falls back to its newest top-level modification. Answers
//! are cached per path and read on a worker thread, never on the UI thread.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// A checkout untouched for this long, with no activity, reads as dormant.
pub(crate) const DORMANT_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A commit date is stable; keep it for a while before asking Git again.
const FRESH: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
struct Entry {
    touched: Option<u64>,
    checked: Option<Instant>,
    scanning: bool,
    generation: u64,
}

static TOUCHED: OnceLock<Mutex<HashMap<PathBuf, Entry>>> = OnceLock::new();

fn cache_map() -> &'static Mutex<HashMap<PathBuf, Entry>> {
    TOUCHED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Seconds since the epoch when `path` was last touched. Starts a background
/// read when no answer is fresh; never blocks the caller.
pub(crate) fn touched(path: &Path, active: bool) -> Option<u64> {
    let now = Instant::now();
    let mut cache = cache_map().lock().ok()?;
    let entry = cache.entry(path.to_owned()).or_default();
    if active {
        // A commit can happen while this session is in use. Recheck when it
        // becomes idle instead of dimming it using a six-hour-old answer.
        entry.checked = None;
        entry.generation = entry.generation.wrapping_add(1);
        return None;
    }
    if entry
        .checked
        .is_some_and(|checked| now.duration_since(checked) < FRESH)
    {
        return entry.touched;
    }
    // An expired answer is unknown until it has been checked again; do not
    // briefly present an active checkout as dormant using stale data.
    let touched = None;
    if entry.scanning {
        return touched;
    }
    entry.scanning = true;
    let generation = entry.generation;
    let scanned = path.to_owned();
    let spawned = std::thread::Builder::new()
        .name("sheprd-project-touched".into())
        .spawn(move || {
            let touched = read(&scanned);
            if let Ok(mut cache) = cache_map().lock()
                && let Some(entry) = cache.get_mut(&scanned)
            {
                if entry.generation == generation {
                    entry.touched = touched;
                    entry.checked = Some(Instant::now());
                }
                entry.scanning = false;
            }
        })
        .is_ok();
    if !spawned {
        entry.scanning = false;
    }
    touched
}

/// Seconds since the epoch, now.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Whether a checkout untouched for long, and not active now, is dormant.
pub(crate) fn is_dormant(touched: Option<u64>, now: u64, active: bool) -> bool {
    !active && touched.is_some_and(|touched| now.saturating_sub(touched) >= DORMANT_AFTER.as_secs())
}

fn read(path: &Path) -> Option<u64> {
    commit(path).or_else(|| newest_top_level(path))
}

fn commit(path: &Path) -> Option<u64> {
    let root = path.to_str()?;
    let bytes = sheprd_vcs::git::git_bytes(
        root,
        &["log", "-1", "--format=%ct"],
        "read the last commit date",
        Instant::now() + Duration::from_secs(2),
        &|| false,
        4096,
    )
    .ok()?;
    String::from_utf8_lossy(&bytes).trim().parse().ok()
}

fn newest_top_level(path: &Path) -> Option<u64> {
    let mut newest = None;
    for entry in fs::read_dir(path).ok()?.flatten() {
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let Ok(seconds) = modified.duration_since(UNIX_EPOCH) else {
            continue;
        };
        let seconds = seconds.as_secs();
        newest = Some(newest.map_or(seconds, |best: u64| best.max(seconds)));
    }
    newest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_invalidates_an_old_cached_answer() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        {
            let mut entries = cache_map()
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            entries.insert(
                root.path().to_owned(),
                Entry {
                    touched: Some(1),
                    checked: Some(Instant::now()),
                    scanning: false,
                    generation: 0,
                },
            );
        }
        assert_eq!(touched(root.path(), true), None);
        let entries = cache_map()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        assert!(
            entries
                .get(root.path())
                .is_some_and(|entry| entry.checked.is_none())
        );
        Ok(())
    }

    #[test]
    fn a_week_without_activity_makes_a_checkout_dormant() {
        let now = 1_000_000_000;
        let quiet = now - DORMANT_AFTER.as_secs();
        assert!(is_dormant(Some(quiet), now, false));
        assert!(!is_dormant(Some(quiet + 1), now, false));
        assert!(!is_dormant(Some(quiet), now, true));
        assert!(!is_dormant(None, now, false));
    }
}
