//! The thread that lists this computer's ports and signals their processes,
//! so neither a scan nor a process taking its time to stop ever blocks the
//! window.

use super::{Command, Error, Listener, Update, Worker, process, scan};
use crate::Result;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use sysinfo::System;

/// Ports open and close at human pace, as the workspace chips are scanned.
const INTERVAL: Duration = Duration::from_secs(5);
/// While only the bar's count wants the ports, they are listed this often.
const BACKGROUND: Duration = Duration::from_secs(30);
/// A failed scan is tried again after this long.
const RETRY: Duration = Duration::from_secs(30);
/// After a signal the next listing comes sooner, to show what it did.
const SETTLE: Duration = Duration::from_millis(300);
/// How long a stopped process has to exit before it is killed.
const GRACE: Duration = Duration::from_secs(3);

/// Starts the worker thread.
pub(super) fn start() -> Result<Worker> {
    let (commands, received) = mpsc::sync_channel(2);
    let (sender, updates) = mpsc::sync_channel(4);
    let background = Arc::new(AtomicBool::new(false));
    let pace = background.clone();
    thread::Builder::new()
        .name("herdr-local-ports".into())
        .spawn(move || run(&received, &sender, &pace))
        .map_err(Error::Worker)?;
    Ok(Worker {
        commands,
        updates,
        background,
    })
}

fn run(
    commands: &mpsc::Receiver<Command>,
    updates: &mpsc::SyncSender<Update>,
    background: &AtomicBool,
) {
    // Linux `sysinfo` otherwise keeps every process's stat file open, which
    // this app's terminals need. Elsewhere a no-op.
    sysinfo::set_open_files_limit(0);
    let mut system = System::new();
    let mut sampler = process::Sampler::default();
    let user = process::user();
    let mut due = Instant::now();
    loop {
        match commands.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(Command::Signal(action, victims)) if crate::demo::active() => {
                // The demo's listeners are made up: the signal is recorded,
                // never sent.
                crate::demo::record(
                    sheprd_demo::Effect::Signal,
                    // i18n: data
                    format!("Would have sent {action:?} to processes {victims:?}"),
                );
                let outcomes = victims
                    .into_iter()
                    .map(|victim| (victim, super::Outcome::Signalled))
                    .collect();
                if updates.send(Update::Signalled(action, outcomes)).is_err() {
                    return;
                }
                continue;
            }
            Ok(Command::Signal(action, victims)) => {
                let outcomes = process::act(&mut system, action, &victims, user, GRACE);
                // Blocks while the UI is behind; a closed section ends it.
                if updates.send(Update::Signalled(action, outcomes)).is_err() {
                    return;
                }
                due = Instant::now() + SETTLE;
                continue;
            }
            Ok(Command::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let started = Instant::now();
        let result = scan(&mut system, &mut sampler, user);
        let pace = if background.load(Ordering::Relaxed) {
            BACKGROUND
        } else {
            INTERVAL
        };
        due = Instant::now() + if result.is_ok() { pace } else { RETRY };
        if updates.send(Update::Listing(started, result)).is_err() {
            return;
        }
    }
}

fn scan(system: &mut System, sampler: &mut process::Sampler, user: u32) -> Result<Vec<Listener>> {
    // The demo lists made-up servers, none of this machine's.
    if crate::demo::active() {
        return Ok(super::demo::listeners());
    }
    let sockets = scan::read().map_err(Error::Scan)?;
    Ok(process::describe(system, sampler, sockets, user))
}
