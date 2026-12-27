//! Which feature runs how many commands on each SSH host, so a busy host can
//! be traced to what keeps asking it. Counts stay in this process's memory;
//! what a command runs is never kept.
//!
//! A feature is the source file that asked, found with `#[track_caller]`, so
//! callers name nothing. Port forwards and host key checks run no command and
//! are not counted.
use std::{
    collections::HashMap,
    fmt,
    panic::Location,
    sync::{Mutex, OnceLock, PoisonError},
    time::Instant,
};

/// Seconds one slot of the recent count covers.
const SLOT_SECONDS: u64 = 5;
/// Slots kept: together the last minute.
const SLOTS: usize = 12;
/// Host and feature pairs kept; past it, the one quiet for longest goes.
const MAX_ENTRIES: usize = 1024;

/// The code that asked for an SSH command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin(&'static Location<'static>);

impl Origin {
    /// The caller of this function or, inside a `#[track_caller]` function,
    /// that function's caller. A closure ends the chain: take it before one.
    #[track_caller]
    #[must_use]
    pub fn here() -> Self {
        Self(Location::caller())
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&feature(self.0.file()))
    }
}

/// `crates/sheprd-gpui/src/chat/link.rs` as `gpui/chat/link`.
fn feature(file: &str) -> String {
    let file = file.replace('\\', "/");
    let file = file.strip_suffix(".rs").unwrap_or(&file);
    let Some((package, module)) = file.rsplit_once("/src/") else {
        return file.to_owned();
    };
    let package = package.rsplit('/').next().unwrap_or(package);
    let package = package.strip_prefix("sheprd-").unwrap_or(package);
    format!("{package}/{module}")
}

/// What came of asking for a command, as far as is known when it is handed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Windows OpenSSH shares no connection, so there every outcome is unknown.
#[cfg_attr(not(any(unix, test)), allow(dead_code))]
pub(crate) enum Outcome {
    /// It runs on a shared connection that is up.
    Connected,
    /// It got no connection.
    Failed,
    /// Its own `ssh` has yet to connect, and reports to its caller alone.
    Unknown,
}

/// How often one feature asked one SSH target for a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallCount {
    /// The `[user@]host` the commands named.
    pub target: String,
    pub feature: String,
    /// Asked for in about the last minute.
    pub last_minute: u64,
    /// Asked for since this process started.
    pub total: u64,
    /// Of `total`, those that got no connection: the host refused or was in
    /// its failure backoff, or the caller timed out or gave up first.
    pub failed: u64,
    /// Of `total`, those left to an `ssh` of their own rather than a shared
    /// connection, so whether they connected is not known here.
    pub unknown: u64,
}

#[derive(Default)]
struct Count {
    total: u64,
    failed: u64,
    unknown: u64,
    recent: [u64; SLOTS],
    /// The slot `recent` is cleared up to, which reading moves too.
    slot: u64,
    /// The slot of the latest call, which only a call moves.
    called: u64,
}

impl Count {
    /// Clears the slots that passed since the last call.
    fn advance(&mut self, slot: u64) {
        for passed in (self.slot + 1..=slot).take(SLOTS) {
            self.recent[(passed % SLOTS as u64) as usize] = 0;
        }
        self.slot = self.slot.max(slot);
    }
}

struct Calls {
    started: Instant,
    counts: HashMap<(String, &'static str), Count>,
}

impl Calls {
    fn new(started: Instant) -> Self {
        Self {
            started,
            counts: HashMap::new(),
        }
    }

    fn slot(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.started).as_secs() / SLOT_SECONDS
    }

    fn record(&mut self, target: &str, file: &'static str, outcome: Outcome, now: Instant) {
        let slot = self.slot(now);
        let key = (target.to_owned(), file);
        if self.counts.len() >= MAX_ENTRIES && !self.counts.contains_key(&key) {
            let quietest = self
                .counts
                .iter()
                .min_by_key(|(_, count)| count.called)
                .map(|(key, _)| key.clone());
            if let Some(quietest) = quietest {
                self.counts.remove(&quietest);
            }
        }
        let count = self.counts.entry(key).or_default();
        count.advance(slot);
        count.called = count.slot;
        count.recent[(count.slot % SLOTS as u64) as usize] += 1;
        count.total += 1;
        match outcome {
            Outcome::Connected => {}
            Outcome::Failed => count.failed += 1,
            Outcome::Unknown => count.unknown += 1,
        }
    }

    fn snapshot(&mut self, now: Instant) -> Vec<CallCount> {
        let slot = self.slot(now);
        self.counts
            .iter_mut()
            .map(|((target, file), count)| {
                count.advance(slot);
                CallCount {
                    target: target.clone(),
                    feature: feature(file),
                    last_minute: count.recent.iter().sum(),
                    total: count.total,
                    failed: count.failed,
                    unknown: count.unknown,
                }
            })
            .collect()
    }
}

fn calls() -> &'static Mutex<Calls> {
    static CALLS: OnceLock<Mutex<Calls>> = OnceLock::new();
    CALLS.get_or_init(|| Mutex::new(Calls::new(Instant::now())))
}

/// Counts a command `origin` asked `target` for.
pub(crate) fn record(target: &str, origin: Origin, outcome: Outcome) {
    calls()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .record(target, origin.0.file(), outcome, Instant::now());
}

/// Every count this process keeps, in no particular order. Only takes a
/// lock, so the UI thread may call it.
#[must_use]
pub fn snapshot() -> Vec<CallCount> {
    calls()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .snapshot(Instant::now())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
