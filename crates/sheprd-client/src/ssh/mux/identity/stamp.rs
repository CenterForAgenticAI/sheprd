//! Config-file stamping and `ssh -v -G` execution for SSH identity caching.
//!
//! Tracks every configuration file OpenSSH reports reading (user config, system
//! config, and `Include`d files), their parent directories, and any unmatched
//! `Include` directory prefixes so config edits anywhere in the include tree
//! invalidate cached identities immediately.
use crate::ssh::{ChildGuard, PROBE_OUTPUT_LIMIT};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    io::{BufRead, BufReader, Read},
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

/// Upper bound on tracked paths per cached identity. Config trees exceeding
/// this limit stay uncached rather than risking an incomplete stamp.
const MAX_WATCHED_PATHS: usize = 256;
/// Maximum bytes buffered for one `ssh -v -G` stderr line before discarding
/// the remainder of that line.
const MAX_STDERR_LINE: usize = 16 * 1024;
/// How long to wait for `stderr` EOF after `ssh -v -G` has exited and closed
/// `stdout`. If a `Match exec` background helper keeps `stderr` open past this
/// grace period, return the resolved output uncached instead of blocking.
const STDERR_POST_EXIT_GRACE: Duration = Duration::from_millis(50);
/// Poll interval for checking cancellation while waiting on `ssh -v -G` or its
/// pipe readers.
const WAIT_POLL: Duration = Duration::from_millis(25);

#[derive(Debug, Clone, PartialEq, Eq)]
struct PathStamp {
    dev: u64,
    ino: u64,
    len: u64,
    modified: Option<SystemTime>,
    ctime_sec: i64,
    ctime_nsec: i64,
}

impl PathStamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            dev: meta.dev(),
            ino: meta.ino(),
            len: meta.len(),
            modified: meta.modified().ok(),
            ctime_sec: meta.ctime(),
            ctime_nsec: meta.ctime_nsec(),
        })
    }
}

/// Snapshot of metadata for every config file and directory that could affect
/// a resolved SSH identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConfigStamp {
    entries: Vec<(PathBuf, Option<PathStamp>)>,
}

impl ConfigStamp {
    pub(super) fn capture_baseline() -> Self {
        Self::capture(baseline_paths())
    }

    pub(super) fn capture(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let unique: BTreeSet<PathBuf> = paths.into_iter().collect();
        let entries = unique
            .into_iter()
            .map(|path| {
                let stamp = PathStamp::of(&path);
                (path, stamp)
            })
            .collect();
        Self { entries }
    }

    pub(super) fn is_unchanged(&self) -> bool {
        self.entries
            .iter()
            .all(|(path, expected)| PathStamp::of(path) == *expected)
    }
}

#[derive(Debug, Default)]
pub(super) struct WatchedPaths {
    /// Files OpenSSH reported actually opening (`Reading configuration data`).
    read_files: BTreeSet<PathBuf>,
    /// Additional files/directories to watch (parent dirs, unmatched `Include`
    /// prefixes, baseline locations).
    extra: BTreeSet<PathBuf>,
    /// Set when path tracking hit a safety bound; caller must not cache.
    overflow: bool,
}

impl WatchedPaths {
    fn insert_read_file(&mut self, path: PathBuf) {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            self.insert_extra(parent.to_path_buf());
        }
        if !self.read_files.contains(&path) && self.total_len() >= MAX_WATCHED_PATHS {
            self.overflow = true;
            return;
        }
        self.read_files.insert(path);
    }

    fn insert_extra(&mut self, path: PathBuf) {
        if path.as_os_str().is_empty() {
            return;
        }
        if !self.extra.contains(&path) && self.total_len() >= MAX_WATCHED_PATHS {
            self.overflow = true;
            return;
        }
        self.extra.insert(path);
    }

    fn total_len(&self) -> usize {
        self.read_files.len() + self.extra.len()
    }

    #[cfg(test)]
    pub(super) fn contains(&self, path: &Path) -> bool {
        self.read_files.contains(path) || self.extra.contains(path)
    }

    /// Build a [`ConfigStamp`] covering baseline paths plus every path observed
    /// during `ssh -v -G`. Returns `None` if tracking overflowed or if a file
    /// OpenSSH just read could not be stat'd (deleted mid-read or truncated).
    pub(super) fn into_stamp(mut self) -> Option<ConfigStamp> {
        if self.overflow {
            return None;
        }
        for path in &self.read_files {
            PathStamp::of(path)?;
        }
        for path in baseline_paths() {
            self.insert_extra(path);
        }
        if self.overflow {
            return None;
        }
        Some(ConfigStamp::capture(
            self.read_files.into_iter().chain(self.extra),
        ))
    }
}

/// Default SSH config files and directories stamped even when absent at lookup
/// time (so creating them later invalidates the cache).
fn baseline_paths() -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(5);
    if let Some(home) = std::env::var_os("HOME") {
        let ssh_dir = PathBuf::from(home).join(".ssh");
        paths.push(ssh_dir.join("config"));
        paths.push(ssh_dir.join("config.d"));
        paths.push(ssh_dir);
    }
    paths.push(PathBuf::from("/etc/ssh/ssh_config"));
    paths.push(PathBuf::from("/etc/ssh/ssh_config.d"));
    paths
}

pub(super) enum RunOutcome {
    Finished {
        status: ExitStatus,
        stdout: Vec<u8>,
        watched: WatchedPaths,
    },
    Cancelled,
    Timeout,
    Failed,
}

#[derive(Default)]
struct ReaderState {
    stdout: Option<std::io::Result<Vec<u8>>>,
    stderr: Option<WatchedPaths>,
}

struct ReaderDropGuard<'a> {
    shared: &'a (Mutex<ReaderState>, Condvar),
    is_stdout: bool,
    completed: bool,
}

impl Drop for ReaderDropGuard<'_> {
    fn drop(&mut self) {
        if !self.completed {
            let (lock, cvar) = self.shared;
            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
            if self.is_stdout {
                state.stdout.get_or_insert_with(|| {
                    Err(std::io::Error::other("ssh -G stdout reader stopped"))
                });
            } else {
                state.stderr.get_or_insert_with(|| WatchedPaths {
                    overflow: true,
                    ..WatchedPaths::default()
                });
            }
            cvar.notify_all();
        }
    }
}

/// Run `ssh -v -G` bounded by `timeout` and `cancelled`, returning stdout and
/// the config paths parsed from OpenSSH's `-v` debug lines. Stderr text is
/// scanned line-by-line and never logged or retained. Both pipe readers are
/// waited on with the caller's deadline and cancellation so a background helper
/// spawned by `Match exec` holding a pipe open can never hang a lookup.
pub(super) fn run_ssh_g(
    command: &mut Command,
    timeout: Duration,
    cancelled: impl Fn() -> bool,
) -> RunOutcome {
    let mut child = match command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => ChildGuard(child),
        Err(_) => return RunOutcome::Failed,
    };
    let (Some(stdout), Some(stderr)) = (child.0.stdout.take(), child.0.stderr.take()) else {
        return RunOutcome::Failed;
    };

    let shared = Arc::new((Mutex::new(ReaderState::default()), Condvar::new()));
    let stdout_shared = Arc::clone(&shared);
    if std::thread::Builder::new()
        .name("herdr-ssh-g-out".into())
        .spawn(move || {
            let mut guard = ReaderDropGuard {
                shared: &stdout_shared,
                is_stdout: true,
                completed: false,
            };
            let mut output = Vec::new();
            let result = stdout
                .take(PROBE_OUTPUT_LIMIT + 1)
                .read_to_end(&mut output)
                .map(|_| output);
            let (lock, cvar) = &*stdout_shared;
            lock.lock().unwrap_or_else(PoisonError::into_inner).stdout = Some(result);
            guard.completed = true;
            cvar.notify_all();
        })
        .is_err()
    {
        return RunOutcome::Failed;
    }

    let stderr_shared = Arc::clone(&shared);
    if std::thread::Builder::new()
        .name("herdr-ssh-g-err".into())
        .spawn(move || {
            let mut guard = ReaderDropGuard {
                shared: &stderr_shared,
                is_stdout: false,
                completed: false,
            };
            let watched = collect_watched_paths(stderr);
            let (lock, cvar) = &*stderr_shared;
            lock.lock().unwrap_or_else(PoisonError::into_inner).stderr = Some(watched);
            guard.completed = true;
            cvar.notify_all();
        })
        .is_err()
    {
        return RunOutcome::Failed;
    }

    let deadline = Instant::now() + timeout;
    let mut stdout_done = false;
    let status = loop {
        match child.0.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => return RunOutcome::Failed,
        }
        if cancelled() {
            return RunOutcome::Cancelled;
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return RunOutcome::Timeout;
        };
        if stdout_done {
            std::thread::sleep(left.min(Duration::from_millis(2)));
        } else {
            let (lock, cvar) = &*shared;
            let state = lock.lock().unwrap_or_else(PoisonError::into_inner);
            if state.stdout.is_some() {
                stdout_done = true;
            } else {
                let (state, _) = cvar
                    .wait_timeout(state, left.min(WAIT_POLL))
                    .unwrap_or_else(|error| error.into_inner());
                stdout_done = state.stdout.is_some();
            }
        }
    };

    // Wait for `stdout` within the caller's deadline/cancellation (a grandchild
    // started by `Match exec` may still hold stdout open after `ssh` exits).
    let (lock, cvar) = &*shared;
    let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
    while state.stdout.is_none() {
        if cancelled() {
            return RunOutcome::Cancelled;
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return RunOutcome::Timeout;
        };
        let (next, _) = cvar
            .wait_timeout(state, left.min(WAIT_POLL))
            .unwrap_or_else(|error| error.into_inner());
        state = next;
    }
    let Some(Ok(stdout)) = state.stdout.take() else {
        return RunOutcome::Failed;
    };
    if stdout.len() as u64 > PROBE_OUTPUT_LIMIT {
        return RunOutcome::Failed;
    }

    // Wait briefly for `stderr` EOF (also bounded by caller deadline and
    // cancellation). If a background helper still holds stderr open, mark the
    // watch list overflowed so the lookup succeeds without caching stale data.
    let stderr_deadline = deadline.min(Instant::now() + STDERR_POST_EXIT_GRACE);
    while state.stderr.is_none() {
        if cancelled() {
            return RunOutcome::Cancelled;
        }
        let Some(left) = stderr_deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let (next, _) = cvar
            .wait_timeout(state, left.min(WAIT_POLL))
            .unwrap_or_else(|error| error.into_inner());
        state = next;
    }
    let watched = state.stderr.take().unwrap_or_else(|| WatchedPaths {
        overflow: true,
        ..WatchedPaths::default()
    });
    RunOutcome::Finished {
        status,
        stdout,
        watched,
    }
}

/// Drain `ssh -v -G` stderr line-by-line, extracting only config paths.
fn collect_watched_paths(stderr: impl Read) -> WatchedPaths {
    let mut reader = BufReader::new(stderr);
    let mut watched = WatchedPaths::default();
    let mut buf = Vec::new();
    let home = std::env::var_os("HOME");
    loop {
        buf.clear();
        let mut truncated = false;
        let read = read_bounded_line(&mut reader, &mut buf, &mut truncated);
        if read == 0 {
            break;
        }
        let Ok(line) = std::str::from_utf8(&buf) else {
            continue;
        };
        let line = line.trim_end_matches(['\r', '\n']);
        if truncated {
            if line.starts_with("debug1: Reading configuration data ")
                || line.contains(": include ")
            {
                watched.overflow = true;
            }
            continue;
        }
        parse_debug_line(line, home.as_deref(), &mut watched);
    }
    watched
}

/// Read one line up to `MAX_STDERR_LINE` bytes, draining any excess bytes of
/// the same line so the child never blocks on a full stderr pipe.
fn read_bounded_line(reader: &mut impl BufRead, out: &mut Vec<u8>, truncated: &mut bool) -> usize {
    let mut total = 0;
    loop {
        let Ok(available) = reader.fill_buf() else {
            return total;
        };
        if available.is_empty() {
            return total;
        }
        let newline_pos = available.iter().position(|&b| b == b'\n');
        let take = newline_pos.map_or(available.len(), |pos| pos + 1);
        let remaining_cap = MAX_STDERR_LINE.saturating_sub(out.len());
        if remaining_cap > 0 {
            let copy = take.min(remaining_cap);
            out.extend_from_slice(&available[..copy]);
            if copy < take {
                *truncated = true;
            }
        } else {
            *truncated = true;
        }
        reader.consume(take);
        total += take;
        if newline_pos.is_some() {
            return total;
        }
    }
}

/// Extract read config files and unmatched `Include` prefixes from one
/// OpenSSH `-v` stderr line.
pub(super) fn parse_debug_line(line: &str, home: Option<&OsStr>, watched: &mut WatchedPaths) {
    if let Some(raw_path) = line.strip_prefix("debug1: Reading configuration data ") {
        if !raw_path.is_empty() {
            watched.insert_read_file(PathBuf::from(raw_path));
        }
        return;
    }

    // Format: `debug1: <config_file> line <N>: include <pattern> matched no files`
    let Some(rest) = line.strip_prefix("debug1: ") else {
        return;
    };
    let Some(without_suffix) = rest.strip_suffix(" matched no files") else {
        return;
    };
    let Some((prefix, pattern)) = without_suffix.rsplit_once(": include ") else {
        return;
    };
    let config_dir = prefix
        .rsplit_once(" line ")
        .filter(|(_, line_no)| !line_no.is_empty() && line_no.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|(file, _)| Path::new(file).parent());
    let Some(expanded) = expand_include_pattern(pattern.trim(), home, config_dir) else {
        watched.overflow = true;
        return;
    };
    let static_prefix = static_glob_prefix(&expanded);
    if static_prefix.as_os_str().is_empty() {
        watched.overflow = true;
        return;
    }
    if let Some(parent) = static_prefix.parent() {
        watched.insert_extra(parent.to_path_buf());
    }
    watched.insert_extra(static_prefix);
}

fn expand_include_pattern(
    pattern: &str,
    home: Option<&OsStr>,
    config_dir: Option<&Path>,
) -> Option<PathBuf> {
    if pattern.is_empty() {
        return None;
    }
    if let Some(rest) = pattern.strip_prefix("~/") {
        if let Some(home) = home {
            return Some(PathBuf::from(home).join(rest));
        }
        if let Some(after_ssh) = rest.strip_prefix(".ssh/")
            && let Some(dir) = config_dir
        {
            return Some(dir.join(after_ssh));
        }
        return None;
    }
    let path = Path::new(pattern);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else if let Some(dir) = config_dir {
        Some(dir.join(path))
    } else {
        home.map(|home| PathBuf::from(home).join(".ssh").join(path))
    }
}

/// Longest path prefix before the first component containing a glob
/// metacharacter (`*`, `?`, `[`).
fn static_glob_prefix(path: &Path) -> PathBuf {
    let mut prefix = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_string_lossy();
                if text.contains(['*', '?', '[']) {
                    break;
                }
                prefix.push(part);
            }
            other => prefix.push(other.as_os_str()),
        }
    }
    prefix
}
