//! When a checkout was last touched, for dimming dormant Spaces rows.
//!
//! A commit date is a cheap signal that survives restarts; a project that
//! never commits falls back to its newest top-level modification. Answers
//! are cached per path on the window and read on a worker thread, never on
//! the UI thread.

use crate::{endpoint::Endpoint, session_model::Sessions, window::SheprdWindow};
use gpui::App;
use sheprd_client::protocol::AgentStatus;
use sheprd_session::{Keeper, Session, Workspace};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// A checkout untouched for this long, with no activity, reads as dormant.
pub(crate) const DORMANT_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A commit date is stable; keep it for a while before asking Git again.
const FRESH: Duration = Duration::from_secs(6 * 60 * 60);
/// Upper bound on cached paths so deleted worktrees cannot grow memory without bound.
const MAX_ENTRIES: usize = 512;

#[derive(Default)]
struct Entry {
    touched: Option<u64>,
    checked: Option<Instant>,
    scanning: bool,
    generation: u64,
}

#[derive(Default)]
struct Shared {
    entries: Mutex<HashMap<PathBuf, Entry>>,
    /// Incremented when a background scan finishes with a result that can
    /// change the sidebar, so hosted stamps notice.
    revision: AtomicU64,
    /// Set alongside `revision` and drained by the window's poll loop so
    /// native Spaces repaints as soon as a scan completes.
    changed: AtomicBool,
}

/// Per-window cache of when each local checkout was last touched.
#[derive(Clone, Default)]
pub(crate) struct ProjectActivity {
    shared: Arc<Shared>,
}

impl ProjectActivity {
    /// Revision bumped whenever a completed scan can change row dimming.
    pub(crate) fn revision(&self) -> u64 {
        self.shared.revision.load(Ordering::Relaxed)
    }

    /// Returns whether a background scan finished with an update since the
    /// last poll, clearing the flag.
    pub(crate) fn take_changed(&self) -> bool {
        self.shared.changed.swap(false, Ordering::AcqRel)
    }

    /// Records that at least one session on `path` is active now, so any
    /// cached timestamp will be rechecked once all sessions on `path` go idle.
    pub(crate) fn mark_active(&self, path: &Path) {
        let Ok(mut cache) = self.shared.entries.lock() else {
            return;
        };
        if let Some(entry) = cache.get_mut(path)
            && (entry.checked.is_some() || entry.scanning)
        {
            // A commit can happen while a session on this checkout is in use.
            // Recheck once every session on it is idle instead of dimming it
            // using a six-hour-old answer.
            entry.touched = None;
            entry.checked = None;
            entry.generation = entry.generation.wrapping_add(1);
        }
    }

    /// Seconds since the epoch when `path` was last touched. Starts a
    /// background read when no answer is fresh; never blocks the caller.
    pub(crate) fn touched(&self, path: &Path, active: bool) -> Option<u64> {
        if active {
            self.mark_active(path);
            return None;
        }
        let checked_at = Instant::now();
        let mut cache = self.shared.entries.lock().ok()?;
        if !cache.contains_key(path) && cache.len() >= MAX_ENTRIES {
            cache.retain(|_, entry| entry.scanning);
        }
        let entry = cache.entry(path.to_owned()).or_default();
        if entry
            .checked
            .is_some_and(|checked| checked_at.duration_since(checked) < FRESH)
        {
            return entry.touched;
        }
        // An expired answer is unknown until it has been checked again; do not
        // briefly present an active checkout as dormant using stale data.
        entry.touched = None;
        entry.checked = None;
        if entry.scanning {
            return None;
        }
        entry.scanning = true;
        let generation = entry.generation;
        let scanned = path.to_owned();
        let shared = Arc::clone(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("sheprd-project-touched".into())
            .spawn(move || {
                let touched = read(&scanned);
                let mut notify = false;
                if let Ok(mut cache) = shared.entries.lock()
                    && let Some(entry) = cache.get_mut(&scanned)
                {
                    if entry.generation == generation {
                        entry.touched = touched;
                        entry.checked = Some(Instant::now());
                        notify = is_dormant(touched, now(), false);
                    } else {
                        // Activity invalidated this scan while it was in flight;
                        // wake the window so a now-idle checkout can start a
                        // fresh read.
                        notify = true;
                    }
                    entry.scanning = false;
                }
                if notify {
                    shared.revision.fetch_add(1, Ordering::Relaxed);
                    shared.changed.store(true, Ordering::Release);
                }
            })
            .is_ok();
        if !spawned {
            entry.scanning = false;
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn seed(&self, path: &Path, touched: Option<u64>) {
        let mut cache = self
            .shared
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache.insert(
            path.to_owned(),
            Entry {
                touched,
                checked: Some(Instant::now()),
                scanning: false,
                generation: 0,
            },
        );
    }

    #[cfg(test)]
    pub(crate) fn is_scanning(&self, path: &Path) -> bool {
        let cache = self
            .shared
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache.get(path).is_some_and(|entry| entry.scanning)
    }

    #[cfg(test)]
    pub(crate) fn is_checked(&self, path: &Path) -> bool {
        let cache = self
            .shared
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache.get(path).is_some_and(|entry| entry.checked.is_some())
    }
}

/// Resolves dormancy for one device's workspaces in a single pass.
///
/// Tracks active paths across every eligible workspace on the device so two
/// sessions sharing a checkout never alternate between invalidating the cache
/// and launching Git reads.
pub(crate) struct DeviceActivity<'a> {
    cache: &'a ProjectActivity,
    local_endpoint: bool,
    local_git_daemon: bool,
    now: u64,
    active_paths: HashSet<&'a Path>,
}

impl<'a> DeviceActivity<'a> {
    pub(crate) fn new(
        cache: &'a ProjectActivity,
        local_endpoint: bool,
        local_git_daemon: bool,
        active_paths: HashSet<&'a Path>,
        now: u64,
    ) -> Self {
        if local_endpoint {
            for path in &active_paths {
                cache.mark_active(path);
            }
        }
        Self {
            cache,
            local_endpoint,
            local_git_daemon,
            now,
            active_paths,
        }
    }

    /// Whether `workspace` should dim as dormant in this render.
    pub(crate) fn dormant(
        &self,
        workspace: &Workspace,
        retained: bool,
        focused: bool,
        shown_status: AgentStatus,
    ) -> bool {
        if !self.local_endpoint
            || retained
            || workspace.cwd.is_empty()
            || (workspace.keeper != Keeper::App && !self.local_git_daemon)
        {
            return false;
        }
        let path = Path::new(&workspace.cwd);
        if self.active_paths.contains(path) {
            return false;
        }
        let touched = self.cache.touched(path, false);
        is_dormant(touched, self.now, focused || is_busy(shown_status))
    }
}

impl SheprdWindow {
    /// Builds one pass of checkout activity for `endpoint`'s workspaces so
    /// native Spaces and hosted Groups apply the exact same eligibility,
    /// shared-folder activity, and dormancy rules.
    pub(crate) fn device_activity<'a>(
        &'a self,
        endpoint_index: usize,
        endpoint: &Endpoint,
        selected: bool,
        session: &'a Session,
        kept_front: Option<&str>,
        cx: &App,
    ) -> DeviceActivity<'a> {
        let local_endpoint =
            endpoint.id == crate::endpoint::LOCAL && !endpoint.connection.target.is_remote();
        let local_git_daemon = local_endpoint && self.local_git_endpoint(endpoint_index);
        let mut active_paths = HashSet::new();
        if local_endpoint {
            for workspace in &session.workspaces {
                if workspace.cwd.is_empty()
                    || (workspace.keeper != Keeper::App && !local_git_daemon)
                    || self.is_closed_project_row(&endpoint.id, &workspace.id, cx)
                {
                    continue;
                }
                let focused = selected
                    && Sessions::front_of(workspace.keeper, session, kept_front)
                        == Some(workspace.id.as_str());
                if focused || is_busy(workspace.status) {
                    active_paths.insert(Path::new(&workspace.cwd));
                }
            }
        }
        DeviceActivity::new(
            &self.project_activity,
            local_endpoint,
            local_git_daemon,
            active_paths,
            now(),
        )
    }
}

/// Whether an agent status indicates active work in a workspace.
pub(crate) fn is_busy(status: AgentStatus) -> bool {
    matches!(status, AgentStatus::Working | AgentStatus::Blocked)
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

    fn workspace(id: &str, cwd: &Path, status: AgentStatus) -> Workspace {
        Workspace {
            id: id.into(),
            keeper: Keeper::App,
            label: id.into(),
            custom_label: false,
            cwd: cwd.to_string_lossy().into_owned(),
            branch: None,
            status,
            worktree: None,
            ahead_behind: None,
            tokens: Vec::new(),
            tabs: Vec::new(),
        }
    }

    #[test]
    fn activity_invalidates_an_old_cached_answer() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let cache = ProjectActivity::default();
        cache.seed(root.path(), Some(1));
        assert_eq!(cache.touched(root.path(), true), None);
        assert!(!cache.is_checked(root.path()));
        Ok(())
    }

    #[test]
    fn shared_checkout_does_not_recheck_while_another_session_is_active() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let cache = ProjectActivity::default();
        let active_ws = workspace("w0", root.path(), AgentStatus::Working);
        let idle_ws = workspace("w1", root.path(), AgentStatus::Idle);
        let now = 1_000_000_000;
        let old = now - DORMANT_AFTER.as_secs() - 60;
        cache.seed(root.path(), Some(old));

        for _ in 0..3 {
            let active_paths = HashSet::from([Path::new(&active_ws.cwd)]);
            let activity = DeviceActivity::new(&cache, true, true, active_paths, now);
            assert!(!activity.dormant(&active_ws, false, false, AgentStatus::Working));
            assert!(!activity.dormant(&idle_ws, false, false, AgentStatus::Idle));
            assert!(
                !cache.is_scanning(root.path()),
                "an idle sibling on an active shared folder must not launch Git"
            );
            assert!(!cache.is_checked(root.path()));
        }
        Ok(())
    }

    #[test]
    fn folded_busy_child_keeps_head_bright_without_invalidating_head_cache() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let cache = ProjectActivity::default();
        let head = workspace("w0", root.path(), AgentStatus::Idle);
        let now = 1_000_000_000;
        let old = now - DORMANT_AFTER.as_secs() - 60;
        cache.seed(root.path(), Some(old));

        let activity = DeviceActivity::new(&cache, true, true, HashSet::new(), now);
        assert!(!activity.dormant(&head, false, false, AgentStatus::Working));
        assert!(cache.is_checked(root.path()));
        assert!(activity.dormant(&head, false, false, AgentStatus::Idle));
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
