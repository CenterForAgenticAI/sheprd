//! Which app instance started each local Herdr daemon (#1251).
//!
//! macOS checks a process's privacy access (Files & Folders, Local Network)
//! against its responsible process: for a daemon this app started, the app
//! instance that spawned it, and for every program in its panes too. Once
//! that instance quits, as on an update or a relaunch, the daemon keeps
//! running but macOS can no longer check the grants given to the app, and
//! denies its panes without asking. A record of who started which daemon lets
//! a later instance tell the user why, and that restarting the daemon fixes it.

use std::{
    collections::HashMap,
    fs, io,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// The file under the app's state directory.
const FILE: &str = "daemon-starters";
/// Held while a run reads, updates, and replaces `FILE`.
const LOCK: &str = "daemon-starters.lock";
/// Daemons remembered at once; more than one only with several sessions.
const LIMIT: usize = 16;

/// A process, told apart from a later one that reuses its pid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Process {
    pub(super) pid: u32,
    pub(super) started: u64,
}

/// `starter` spawned `daemon`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub(super) daemon: Process,
    pub(super) starter: Process,
}

/// Remembers that this app instance started the daemon now running as `pid`.
/// Blocking: reads the process table and writes a file.
pub(super) fn record(pid: u32) {
    let Some(dir) = sheprd_client::local_path::state_dir() else {
        return;
    };
    let me = std::process::id();
    let result = update(&dir, |records| {
        let mut pids: Vec<u32> = records
            .iter()
            .map(|record| record.daemon.pid)
            .chain([pid, me])
            .collect();
        pids.sort_unstable();
        pids.dedup();
        let table = start_times(&pids);
        let (Some(daemon), Some(starter)) = (process(&table, pid), process(&table, me)) else {
            return None;
        };
        Some(recorded(records, Record { daemon, starter }, |process| {
            alive(&table, process)
        }))
    });
    if let Err(error) = result {
        tracing::debug!(%error, "Could not record which app started the daemon");
    }
}

/// Replaces the records in `dir` with what `change` makes of them, if
/// anything. Windows of this and other app runs can start daemons at once,
/// so the whole step holds a lock, or one would drop the other's record.
fn update(dir: &Path, change: impl FnOnce(Vec<Record>) -> Option<Vec<Record>>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join(LOCK))?;
    // Released when `lock` closes, also if this run dies holding it.
    lock.lock()?;
    match change(read(dir)) {
        Some(records) => write(dir, &records),
        None => Ok(()),
    }
}

/// Whether the daemon running as `pid` was started by an app instance that
/// has quit since, so its panes lost the app's privacy access. Blocking.
pub(super) fn orphaned(pid: u32) -> bool {
    let Some(dir) = sheprd_client::local_path::state_dir() else {
        return false;
    };
    let records = read(&dir);
    let Some(record) = records.iter().find(|record| record.daemon.pid == pid) else {
        return false;
    };
    let table = start_times(&[pid, record.starter.pid]);
    let Some(daemon) = process(&table, pid) else {
        return false;
    };
    starter_quit(&records, daemon, |process| alive(&table, process))
}

/// Whether `daemon` has a record whose starter is no longer running. A
/// daemon without one was started by someone else, such as the user in a
/// terminal, and keeps that terminal's access while it runs.
pub(super) fn starter_quit(
    records: &[Record],
    daemon: Process,
    alive: impl Fn(Process) -> bool,
) -> bool {
    records
        .iter()
        .find(|record| record.daemon == daemon)
        .is_some_and(|record| !alive(record.starter))
}

/// `records` with `new` added, forgetting daemons that are gone and any
/// earlier record of the same one, keeping the newest `LIMIT`.
pub(super) fn recorded(
    records: Vec<Record>,
    new: Record,
    alive: impl Fn(Process) -> bool,
) -> Vec<Record> {
    let mut records: Vec<Record> = records
        .into_iter()
        .filter(|record| record.daemon.pid != new.daemon.pid && alive(record.daemon))
        .collect();
    records.push(new);
    let excess = records.len().saturating_sub(LIMIT);
    records.drain(..excess);
    records
}

/// One record per line: daemon pid, its start, starter pid, its start.
pub(super) fn parse(text: &str) -> Vec<Record> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace().map(str::parse::<u64>);
            let mut next = || fields.next()?.ok();
            let mut process = || {
                Some(Process {
                    pid: u32::try_from(next()?).ok()?,
                    started: next()?,
                })
            };
            Some(Record {
                daemon: process()?,
                starter: process()?,
            })
        })
        .take(LIMIT)
        .collect()
}

pub(super) fn format(records: &[Record]) -> String {
    records
        .iter()
        .map(|Record { daemon, starter }| {
            format!(
                "{} {} {} {}\n",
                daemon.pid, daemon.started, starter.pid, starter.started
            )
        })
        .collect()
}

fn read(dir: &Path) -> Vec<Record> {
    fs::read_to_string(dir.join(FILE))
        .map(|text| parse(&text))
        .unwrap_or_default()
}

fn write(dir: &Path, records: &[Record]) -> io::Result<()> {
    // Unique per write, so no two writers ever share a temporary file.
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let write = WRITES.fetch_add(1, Ordering::Relaxed);
    let temporary = dir.join(format!("{FILE}.{}.{write}.tmp", std::process::id()));
    fs::write(&temporary, format(records))?;
    fs::rename(&temporary, dir.join(FILE)).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// When each of `pids` that is running started.
fn start_times(pids: &[u32]) -> HashMap<u32, u64> {
    let pids: Vec<Pid> = pids.iter().copied().map(Pid::from_u32).collect();
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        true,
        ProcessRefreshKind::nothing(),
    );
    system
        .processes()
        .values()
        .map(|process| (process.pid().as_u32(), process.start_time()))
        .collect()
}

fn process(table: &HashMap<u32, u64>, pid: u32) -> Option<Process> {
    table.get(&pid).map(|&started| Process { pid, started })
}

fn alive(table: &HashMap<u32, u64>, process: Process) -> bool {
    table.get(&process.pid) == Some(&process.started)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
