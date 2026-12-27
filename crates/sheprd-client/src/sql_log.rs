//! Bounded diagnostics for Sheprd's SQLite stores. The storage crates already
//! link rusqlite. Keep it out of clients that only speak the wire protocol.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hasher},
    time::{Duration, Instant},
};

const WINDOW: Duration = Duration::from_secs(30);
const MAX_QUERIES: usize = 128;
const MAX_REPORTS: usize = 8;
const SLOW_MS: u64 = 25;
const HOT: Duration = Duration::from_millis(100);
const HOT_CALLS: u64 = 1_000;
const LARGE_SCAN: i32 = 10_000;

/// Attach after opening a Sheprd-owned database. Only request completion
/// events, never expanded SQL, parameters, file names, or individual rows.
/// This small adapter compiles where rusqlite is already a dependency.
#[macro_export]
macro_rules! profile_sql {
    ($connection:expr, $store:literal, $read_only:expr) => {{
        use rusqlite::{
            StatementStatus,
            trace::{TraceEvent, TraceEventCodes},
        };
        if let Some(mut log) = $crate::sql_log::Profile::enabled($store, $read_only) {
            let result = $connection.trace_v2(
                TraceEventCodes::SQLITE_TRACE_PROFILE,
                Some(move |event: TraceEvent<'_>| {
                    if let TraceEvent::Profile(stmt, elapsed) = event {
                        log.record(
                            &stmt.sql(),
                            elapsed,
                            stmt.get_status(StatementStatus::FullscanStep),
                            || {
                                // SQLite accumulates counters for the lifetime of
                                // a prepared statement, including cached reuses.
                                $crate::sql_log::Counters {
                                    runs: stmt.get_status(StatementStatus::Run),
                                    sorts: stmt.get_status(StatementStatus::Sort),
                                    auto_index: stmt.get_status(StatementStatus::AutoIndex),
                                    vm_steps: stmt.get_status(StatementStatus::VmStep),
                                }
                            },
                        );
                    }
                }),
            );
            if result.is_err() {
                $crate::sql_log::unavailable($store);
            }
        }
    }};
}

/// A logging failure must never prevent opening a database.
#[doc(hidden)]
pub fn unavailable(store: &'static str) {
    tracing::warn!(store, "SQLite profiling unavailable");
}

#[doc(hidden)]
pub struct Counters {
    pub runs: i32,
    pub sorts: i32,
    pub auto_index: i32,
    pub vm_steps: i32,
}

#[derive(Default)]
struct Work {
    calls: u64,
    /// Kept whole: runs under a millisecond add up too.
    total: Duration,
    peak: Duration,
    reported: bool,
}

#[doc(hidden)]
pub struct Profile {
    store: &'static str,
    read_only: bool,
    threshold: Duration,
    start: Instant,
    reports: usize,
    work: HashMap<u64, Work>,
}

impl Profile {
    pub fn enabled(store: &'static str, read_only: bool) -> Option<Self> {
        if !tracing::enabled!(tracing::Level::INFO) {
            return None;
        }
        let setting = std::env::var("SHEPRD_SQL_LOG_MS").ok();
        if setting.as_deref() == Some("off") {
            return None;
        }
        let threshold = setting.and_then(|s| s.parse().ok()).unwrap_or(SLOW_MS);
        Some(Self::new(store, read_only, threshold))
    }

    fn new(store: &'static str, read_only: bool, threshold_ms: u64) -> Self {
        Self {
            store,
            read_only,
            threshold: Duration::from_millis(threshold_ms),
            start: Instant::now(),
            reports: 0,
            work: HashMap::new(),
        }
    }

    pub fn record(
        &mut self,
        sql: &str,
        elapsed: Duration,
        scan: i32,
        counters: impl FnOnce() -> Counters,
    ) {
        self.record_at(sql, elapsed, scan, counters, Instant::now());
    }

    fn record_at(
        &mut self,
        sql: &str,
        elapsed: Duration,
        scan: i32,
        counters: impl FnOnce() -> Counters,
        now: Instant,
    ) {
        if now.saturating_duration_since(self.start) >= WINDOW {
            self.start = now;
            self.work.clear();
            self.reports = 0;
        }
        if self.reports >= MAX_REPORTS || sql.is_empty() {
            return;
        }
        let mut hash = DefaultHasher::new();
        hash.write(sql.as_bytes());
        let id = hash.finish();
        let mut overflow = Work::default();
        let work = if self.work.len() < MAX_QUERIES {
            self.work.entry(id).or_default()
        } else {
            // A new slow statement still deserves a report after a burst
            // of distinct queries, without growing the table.
            self.work.get_mut(&id).unwrap_or(&mut overflow)
        };
        if work.reported {
            return;
        }
        work.calls += 1;
        work.total = work.total.saturating_add(elapsed);
        work.peak = work.peak.max(elapsed);
        if elapsed < self.threshold
            && scan < LARGE_SCAN
            && work.total < HOT
            && work.calls < HOT_CALLS
        {
            return;
        }
        let counts = counters();
        let runs = counts.runs.max(1);
        let scan_per_run = scan / runs;
        let reason = if elapsed >= self.threshold {
            "elapsed"
        } else if scan_per_run >= LARGE_SCAN {
            "scan"
        } else if work.total >= HOT {
            "total"
        } else if work.calls >= HOT_CALLS {
            "frequency"
        } else {
            return;
        };
        work.reported = true;
        self.reports += 1;
        tracing::info!(
            store = self.store,
            read_only = self.read_only,
            query_id = %format_args!("{id:016x}"),
            sql = %shape(sql),
            reason,
            elapsed_ms = millis(elapsed),
            calls = work.calls,
            total_ms = millis(work.total),
            peak_ms = millis(work.peak),
            scan_per_run,
            stmt_runs = runs,
            stmt_sorts = counts.sorts,
            stmt_autoindex_rows = counts.auto_index,
            stmt_vm_steps = counts.vm_steps,
            "SQLite query"
        );
    }
}

fn millis(time: Duration) -> u64 {
    time.as_millis().try_into().unwrap_or(u64::MAX)
}

// Only fixed vocabulary reaches the log. Mask every other token, including
// identifiers, literals and parameter names. Never fall back to the input.
fn shape(sql: &str) -> String {
    let mut out = String::new();
    let mut input = sql.bytes().peekable();
    while let Some(byte) = input.next() {
        if out.len() >= 220 {
            out.push_str(" ...");
            break;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'-' && input.next_if_eq(&b'-').is_some() {
            input.find(|&b| b == b'\n');
            continue;
        }
        if byte == b'/' && input.next_if_eq(&b'*').is_some() {
            while let Some(b) = input.next() {
                if b == b'*' && input.next_if_eq(&b'/').is_some() {
                    break;
                }
            }
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        if matches!(byte, b'\'' | b'"' | b'`' | b'[') {
            let end = if byte == b'[' { b']' } else { byte };
            while let Some(b) = input.next() {
                if b == end && (end == b']' || input.next_if_eq(&end).is_none()) {
                    break;
                }
            }
            out.push('?');
        } else if b"(),.*=<>+-/%".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let mut word = vec![byte];
            while let Some(b) =
                input.next_if(|b| b.is_ascii_alphanumeric() || *b == b'_' || !b.is_ascii())
            {
                if word.len() < 32 {
                    word.push(b);
                }
            }
            word.make_ascii_lowercase();
            let token = std::str::from_utf8(&word).unwrap_or_default();
            out.push_str(match token {
                "select" | "from" | "where" | "and" | "or" | "in" | "not" | "exists" | "is"
                | "null" | "insert" | "into" | "values" | "update" | "set" | "delete"
                | "replace" | "join" | "on" | "left" | "inner" | "with" | "as" | "distinct"
                | "count" | "sum" | "order" | "group" | "by" | "asc" | "desc" | "limit"
                | "offset" | "like" | "match" | "pragma" | "begin" | "commit" | "rollback"
                | "create" | "table" | "index" | "file_cursors" | "sessions" | "events"
                | "hosts" | "agent_days" | "usage" | "trace_heads" | "trace_journal"
                | "trace_peers" | "trace_replica" | "trace_retention" | "trace_streams"
                | "trace_versions" | "plan_reads" | "turn_settings" | "memories" | "starts"
                | "items" | "thumbs" | "repos" | "issues" | "runs" | "scripts" | "steps"
                | "requests" | "agents" | "event_log" | "session_id" | "host_id" | "id" | "at"
                | "seq" | "kind" | "path" | "clock" | "replica" | "agent" | "user_version"
                | "data_version" | "wal_checkpoint" => token,
                _ => "?",
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::sql_log::{
        Counters, HOT_CALLS, LARGE_SCAN, MAX_QUERIES, MAX_REPORTS, Profile, WINDOW, shape,
    };
    use std::time::Duration;

    fn once() -> Counters {
        Counters {
            runs: 1,
            sorts: 0,
            auto_index: 0,
            vm_steps: 1,
        }
    }

    #[test]
    fn sql_shapes_never_print_values_comments_or_arbitrary_identifiers() {
        let sql = "SELECT 'path''/private/file', 01234, X'FA', \"secret\", [token], `key` FROM file_cursors
                   -- select events
                   WHERE session_id = ?1 /* update sessions */ AND path = :password";
        assert_eq!(
            shape(sql),
            "select ? , ? , ? ? , ? , ? , ? from file_cursors where session_id = ? and path = ?"
        );
        assert_eq!(shape("SELECT 'unterminated session_id"), "select ?");
        assert_eq!(shape("SELECT /* private path"), "select");
        assert!(shape(&"select file_cursors ".repeat(200)).len() < 256);
        assert_eq!(
            shape("SELECT '🦀', $secret, @secret, ?42"),
            "select ? , ? , ? , ?"
        );
    }

    #[test]
    fn sql_budget_groups_hot_queries_and_distinguishes_lifetime_counters() {
        let mut log = Profile::new("test", true, 25);
        let now = log.start;
        let ms = Duration::from_millis;
        log.record_at("slow", ms(25), 0, once, now);
        log.record_at("slow", ms(250), 0, || panic!("already reported"), now);
        assert_eq!(log.reports, 1);
        log.record_at("scan", ms(0), LARGE_SCAN, once, now);
        log.record_at(
            "cached",
            ms(0),
            LARGE_SCAN,
            || Counters { runs: 2, ..once() },
            now,
        );
        assert_eq!(log.reports, 2);
        for _ in 0..9 {
            log.record_at("total", ms(10), 0, || panic!("fast path"), now);
        }
        log.record_at("total", ms(10), 0, once, now);
        assert_eq!(log.reports, 3);
        for _ in 0..HOT_CALLS {
            log.record_at("frequent", ms(0), 0, once, now);
        }
        assert_eq!(log.reports, 4);
        log.record_at("slow", ms(25), 0, once, now + WINDOW);
        assert_eq!(log.reports, 1);
        assert_eq!(log.work.len(), 1);
    }

    #[test]
    fn sql_runs_under_a_millisecond_add_up_to_the_total() {
        let mut log = Profile::new("test", true, 25);
        let now = log.start;
        let run = Duration::from_micros(900);
        for _ in 0..111 {
            log.record_at("quick", run, 0, || panic!("99.9 ms so far"), now);
        }
        log.record_at("quick", run, 0, once, now);
        assert_eq!(log.reports, 1);
    }

    #[test]
    fn sql_memory_and_output_are_bounded_even_with_dynamic_statements() {
        let mut log = Profile::new("test", false, 25);
        for n in 0..MAX_QUERIES * 2 {
            log.record(&format!("fast {n}"), Duration::ZERO, 0, once);
        }
        assert_eq!(log.work.len(), MAX_QUERIES);
        assert_eq!(log.reports, 0);
        for n in 0..MAX_REPORTS * 2 {
            log.record(&format!("slow {n}"), Duration::from_secs(1), 0, once);
        }
        assert_eq!(log.reports, MAX_REPORTS);
        assert_eq!(log.work.len(), MAX_QUERIES);
    }
}
