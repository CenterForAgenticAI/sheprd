#![allow(clippy::unwrap_used)]

use super::*;
use std::sync::{Condvar, Mutex};

/// Waits up to a few seconds for the hub's attempt to settle.
fn settle(hub: &mut Hub) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while matches!(hub.state(), State::Connecting(_)) {
        assert!(Instant::now() < deadline, "the attempt never finished");
        hub.poll();
        std::thread::yield_now();
    }
}

// The upgrade test's join: records each attempt and holds the first until
// the test lets it fail, so a start can be asked for while it is in flight.
static UPGRADE_CALLS: Mutex<Vec<Start>> = Mutex::new(Vec::new());
static UPGRADE_GATE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

fn upgrade_join(start: Start) -> Result<CoreBackend, Error> {
    UPGRADE_CALLS.lock().unwrap().push(start);
    if start == Start::Join {
        let (open, wake) = &UPGRADE_GATE;
        let mut open = open.lock().unwrap();
        while !*open {
            open = wake.wait(open).unwrap();
        }
    }
    Err(Error::NotBundled)
}

#[test]
fn a_start_asked_for_during_a_join_runs_when_the_join_fails() {
    let mut hub = Hub::with_join(upgrade_join);
    hub.connect(Start::Join);
    // A restored tab's join is in flight when the user asks for a terminal.
    hub.connect(Start::IfMissing);
    {
        let (open, wake) = &UPGRADE_GATE;
        *open.lock().unwrap() = true;
        wake.notify_all();
    }
    settle(&mut hub);
    assert_eq!(
        *UPGRADE_CALLS.lock().unwrap(),
        [Start::Join, Start::IfMissing]
    );
    assert!(matches!(
        hub.state(),
        State::Unavailable(error) if matches!(**error, Error::NotBundled)
    ));
}

static RETRY_CALLS: Mutex<Vec<Start>> = Mutex::new(Vec::new());

fn retry_join(start: Start) -> Result<CoreBackend, Error> {
    RETRY_CALLS.lock().unwrap().push(start);
    Err(Error::NotBundled)
}

#[test]
fn a_failed_join_waits_before_joining_again_but_a_start_does_not() {
    let mut hub = Hub::with_join(retry_join);
    hub.connect(Start::Join);
    settle(&mut hub);
    // Restored tabs ask again on every tick; none of these may dial.
    for _ in 0..50 {
        hub.connect(Start::Join);
        hub.poll();
    }
    assert_eq!(*RETRY_CALLS.lock().unwrap(), [Start::Join]);
    hub.connect(Start::IfMissing);
    settle(&mut hub);
    assert_eq!(
        *RETRY_CALLS.lock().unwrap(),
        [Start::Join, Start::IfMissing]
    );
}

static RESTORE_CALLS: Mutex<Vec<Start>> = Mutex::new(Vec::new());

fn restore_join(start: Start) -> Result<CoreBackend, Error> {
    RESTORE_CALLS.lock().unwrap().push(start);
    Err(Error::NotBundled)
}

#[test]
fn a_restored_tab_starts_a_missing_core_but_waits_after_a_failure() {
    let mut hub = Hub::with_join(restore_join);
    // After a reboot no core runs; a restored tab may start one.
    hub.connect_restored();
    settle(&mut hub);
    // It asks again on every tick; none of these may dial while cooling.
    for _ in 0..50 {
        hub.connect_restored();
        hub.poll();
    }
    assert_eq!(*RESTORE_CALLS.lock().unwrap(), [Start::IfMissing]);
}

#[cfg(unix)]
#[test]
fn adopting_a_restarted_cores_link_makes_it_the_hubs() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::with_join(|_| Err(Error::NotBundled));
    hub.connect(Start::Join);
    settle(&mut hub);
    assert!(matches!(hub.state(), State::Unavailable(_)));
    hub.adopt(crate::core_terminals::testing::idle_core(dir.path()));
    assert!(hub.backend().is_some());
    assert!(!hub.cooling(), "the failure before it is forgotten");
}

/// A join that finds no core running, and a start that finds none installed.
fn uninstalled_join(start: Start) -> Result<CoreBackend, Error> {
    Err(match start {
        Start::Join => sheprd_core_client::Error::Connect {
            path: "herdr-core.sock".into(),
            source: std::io::ErrorKind::NotFound.into(),
        }
        .into(),
        Start::IfMissing => Error::NotBundled,
    })
}

#[test]
fn a_join_retry_keeps_a_missing_core_missing_until_one_is_installed() {
    let mut hub = Hub::with_join(uninstalled_join);
    hub.retry = Duration::ZERO;
    hub.installed = || false;
    hub.connect(Start::Join);
    settle(&mut hub);
    assert!(!hub.lacks_core(), "a core that is not running may be there");
    hub.connect(Start::IfMissing);
    settle(&mut hub);
    assert!(hub.lacks_core());
    for _ in 0..2 {
        hub.connect(Start::Join);
        assert!(hub.lacks_core(), "while the retry is in flight");
        settle(&mut hub);
        assert!(hub.lacks_core(), "after the retry");
    }
    hub.installed = || true;
    hub.connect(Start::Join);
    settle(&mut hub);
    assert!(!hub.lacks_core(), "a core was installed since");
}
