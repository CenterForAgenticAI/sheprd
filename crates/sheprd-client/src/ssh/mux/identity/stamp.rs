//! Config-file stamping and `ssh -v -G` execution for SSH identity caching.
//!
//! Tracks every configuration file OpenSSH reports reading (user config, system
//! config, and `Include`d files), their parent directories, and any unmatched
//! `Include` directory prefixes so config edits anywhere in the include tree
//! invalidate cached identities immediately.
use crate::ssh::{ChildGuard, PROBE_OUTPUT_LIMIT};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
};
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    io::{ErrorKind, Read},
    os::{fd::AsFd, unix::fs::MetadataExt},
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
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
/// grace period, close the pipe and return the resolved output uncached.
const STDERR_POST_EXIT_GRACE: Duration = Duration::from_millis(50);
/// Poll interval for checking cancellation while waiting on `ssh -v -G`.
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

enum Drain {
    Open,
    Eof,
    Error,
}

struct StderrScanner {
    line: Vec<u8>,
    truncated: bool,
    home: Option<OsString>,
    watched: WatchedPaths,
}

impl StderrScanner {
    fn new() -> Self {
        Self {
            line: Vec::new(),
            truncated: false,
            home: std::env::var_os("HOME"),
            watched: WatchedPaths::default(),
        }
    }

    fn push(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let (part, newline) = match bytes.iter().position(|&b| b == b'\n') {
                Some(pos) => {
                    let part = &bytes[..pos];
                    bytes = &bytes[pos + 1..];
                    (part, true)
                }
                None => {
                    let part = bytes;
                    bytes = &[];
                    (part, false)
                }
            };
            let room = MAX_STDERR_LINE.saturating_sub(self.line.len());
            if room > 0 {
                let take = part.len().min(room);
                self.line.extend_from_slice(&part[..take]);
                if take < part.len() {
                    self.truncated = true;
                }
            } else if !part.is_empty() {
                self.truncated = true;
            }
            if newline {
                self.flush_line();
            }
        }
    }

    fn finish(&mut self) {
        if !self.line.is_empty() {
            self.flush_line();
        }
    }

    fn flush_line(&mut self) {
        if let Ok(text) = std::str::from_utf8(&self.line) {
            let line = text.trim_end_matches(['\r', '\n']);
            if self.truncated {
                if line.starts_with("debug1: Reading configuration data ")
                    || line.contains(": include ")
                {
                    self.watched.overflow = true;
                }
            } else {
                parse_debug_line(line, self.home.as_deref(), &mut self.watched);
            }
        }
        self.line.clear();
        self.truncated = false;
    }
}

fn set_nonblocking(fd: &impl AsFd) -> bool {
    let Ok(flags) = fcntl_getfl(fd) else {
        return false;
    };
    fcntl_setfl(fd, flags | OFlags::NONBLOCK).is_ok()
}

fn drain_stdout(reader: &mut impl Read, out: &mut Vec<u8>, scratch: &mut [u8]) -> Drain {
    loop {
        match reader.read(scratch) {
            Ok(0) => return Drain::Eof,
            Ok(n) => {
                out.extend_from_slice(&scratch[..n]);
                if out.len() as u64 > PROBE_OUTPUT_LIMIT {
                    return Drain::Error;
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Drain::Open,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Drain::Error,
        }
    }
}

fn drain_stderr(reader: &mut impl Read, scanner: &mut StderrScanner, scratch: &mut [u8]) -> Drain {
    loop {
        match reader.read(scratch) {
            Ok(0) => return Drain::Eof,
            Ok(n) => scanner.push(&scratch[..n]),
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Drain::Open,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Drain::Error,
        }
    }
}

fn poll_once(fds: &mut [PollFd<'_>], timeout: Duration) -> bool {
    let ts = Timespec::try_from(timeout).unwrap_or(Timespec {
        tv_sec: i64::MAX,
        tv_nsec: 0,
    });
    match poll(fds, Some(&ts)) {
        Ok(_) | Err(rustix::io::Errno::INTR) => true,
        Err(_) => false,
    }
}

/// Run `ssh -v -G` bounded by `timeout` and `cancelled` on the calling thread
/// using non-blocking `poll`, returning stdout and the config paths parsed from
/// OpenSSH's `-v` debug lines. Stderr text is scanned line-by-line and never
/// logged or retained, and both pipes close immediately on return so background
/// helpers spawned by `Match exec` never hang lookups or leak reader threads.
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
    let (mut stdout, mut stderr) = match (child.0.stdout.take(), child.0.stderr.take()) {
        (Some(out), Some(err)) if set_nonblocking(&out) && set_nonblocking(&err) => {
            (Some(out), Some(err))
        }
        _ => return RunOutcome::Failed,
    };

    let deadline = Instant::now() + timeout;
    let mut status: Option<ExitStatus> = None;
    let mut stderr_grace: Option<Instant> = None;
    let mut out_buf = Vec::new();
    let mut scratch = [0u8; 4096];
    let mut scanner = StderrScanner::new();

    loop {
        if let Some(ref mut out) = stdout {
            match drain_stdout(out, &mut out_buf, &mut scratch) {
                Drain::Open => {}
                Drain::Eof => stdout = None,
                Drain::Error => return RunOutcome::Failed,
            }
        }
        if let Some(ref mut err) = stderr {
            match drain_stderr(err, &mut scanner, &mut scratch) {
                Drain::Open => {}
                Drain::Eof => {
                    scanner.finish();
                    stderr = None;
                }
                Drain::Error => {
                    scanner.watched.overflow = true;
                    stderr = None;
                }
            }
        }

        if status.is_none() {
            match child.0.try_wait() {
                Ok(Some(code)) => status = Some(code),
                Ok(None) => {}
                Err(_) => return RunOutcome::Failed,
            }
        }

        if let Some(code) = status {
            if stdout.is_none() && stderr.is_none() {
                return RunOutcome::Finished {
                    status: code,
                    stdout: out_buf,
                    watched: scanner.watched,
                };
            }
            if stdout.is_none() {
                let now = Instant::now();
                let grace =
                    *stderr_grace.get_or_insert_with(|| deadline.min(now + STDERR_POST_EXIT_GRACE));
                if now >= grace {
                    if let Some(ref mut err) = stderr
                        && matches!(drain_stderr(err, &mut scanner, &mut scratch), Drain::Eof)
                    {
                        scanner.finish();
                        return RunOutcome::Finished {
                            status: code,
                            stdout: out_buf,
                            watched: scanner.watched,
                        };
                    }
                    drop(stderr);
                    scanner.watched.overflow = true;
                    return RunOutcome::Finished {
                        status: code,
                        stdout: out_buf,
                        watched: scanner.watched,
                    };
                }
            }
        }

        if cancelled() {
            return RunOutcome::Cancelled;
        }
        let now = Instant::now();
        let Some(left) = deadline.checked_duration_since(now) else {
            return RunOutcome::Timeout;
        };
        let wait = match stderr_grace {
            Some(grace) => left
                .min(grace.saturating_duration_since(now))
                .min(WAIT_POLL),
            None => left.min(WAIT_POLL),
        };

        match (stdout.as_ref(), stderr.as_ref()) {
            (Some(out), Some(err)) => {
                let mut fds = [
                    PollFd::new(out, PollFlags::IN),
                    PollFd::new(err, PollFlags::IN),
                ];
                if !poll_once(&mut fds, wait) {
                    return RunOutcome::Failed;
                }
            }
            (Some(out), None) => {
                let mut fds = [PollFd::new(out, PollFlags::IN)];
                if !poll_once(&mut fds, wait) {
                    return RunOutcome::Failed;
                }
            }
            (None, Some(err)) => {
                let mut fds = [PollFd::new(err, PollFlags::IN)];
                if !poll_once(&mut fds, wait) {
                    return RunOutcome::Failed;
                }
            }
            (None, None) => {
                std::thread::sleep(wait.min(Duration::from_millis(2)));
            }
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
