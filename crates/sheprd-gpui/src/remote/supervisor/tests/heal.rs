//! Self-healing watcher in [`Supervisor`]: automatically restarts a daemon
//! that stops answering after consecutive missed polls, backs off while an
//! outage persists, and stops when the binary is missing or remote control is
//! turned off.

use super::*;
use std::sync::atomic::AtomicBool;

static HEAL_DOWN: AtomicBool = AtomicBool::new(false);
static HEAL_RESTARTS: AtomicUsize = AtomicUsize::new(0);

fn healing_daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    if HEAL_DOWN.load(Ordering::SeqCst) {
        return Err(control::Error::NoAnswer);
    }
    match request {
        Request::Status => Ok(Response::Status(status(1))),
        Request::Devices => Ok(Response::Devices { devices: vec![] }),
        _ => Ok(Response::Done),
    }
}

#[gpui::test]
fn a_daemon_that_stops_answering_is_restarted_automatically(cx: &mut TestAppContext) {
    HEAL_DOWN.store(false, Ordering::SeqCst);
    HEAL_RESTARTS.store(0, Ordering::SeqCst);

    cx.update(|cx| {
        Supervisor::fixture(cx, on(), healing_daemon);
        cx.global_mut::<Supervisor>().restart = |_| {
            HEAL_RESTARTS.fetch_add(1, Ordering::SeqCst);
            HEAL_DOWN.store(false, Ordering::SeqCst);
            Ok(Outcome::Started)
        };
    });

    // Healthy at first.
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    cx.update(|cx| assert!(matches!(Supervisor::health(cx), Health::Running(_))));
    assert_eq!(HEAL_RESTARTS.load(Ordering::SeqCst), 0);

    // First missed poll marks it down, without restarting on a single blip.
    HEAL_DOWN.store(true, Ordering::SeqCst);
    cx.update(|cx| cx.global_mut::<Supervisor>().poke = true);
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    cx.update(|cx| assert!(matches!(Supervisor::health(cx), Health::NotRunning(_))));
    assert_eq!(HEAL_RESTARTS.load(Ordering::SeqCst), 0);

    // Second consecutive missed poll triggers automatic recovery on the next tick.
    cx.update(|cx| cx.global_mut::<Supervisor>().poke = true);
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    assert_eq!(HEAL_RESTARTS.load(Ordering::SeqCst), 1);

    // Follow-up poll (triggered by `poke` after restart) sees the healed daemon.
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    cx.update(|cx| assert!(matches!(Supervisor::health(cx), Health::Running(_))));
}

static TRANSIENT_DOWN: AtomicBool = AtomicBool::new(false);
static TRANSIENT_RESTARTS: AtomicUsize = AtomicUsize::new(0);

fn transient_daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    if TRANSIENT_DOWN.load(Ordering::SeqCst) {
        return Err(control::Error::NoAnswer);
    }
    match request {
        Request::Status => Ok(Response::Status(status(0))),
        Request::Devices => Ok(Response::Devices { devices: vec![] }),
        _ => Ok(Response::Done),
    }
}

#[gpui::test]
fn a_single_transient_miss_does_not_restart_the_daemon(cx: &mut TestAppContext) {
    TRANSIENT_DOWN.store(true, Ordering::SeqCst);
    TRANSIENT_RESTARTS.store(0, Ordering::SeqCst);

    cx.update(|cx| {
        Supervisor::fixture(cx, on(), transient_daemon);
        cx.global_mut::<Supervisor>().restart = |_| {
            TRANSIENT_RESTARTS.fetch_add(1, Ordering::SeqCst);
            Ok(Outcome::Started)
        };
    });

    // Miss 1.
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    // Recovers before miss 2.
    TRANSIENT_DOWN.store(false, Ordering::SeqCst);
    cx.update(|cx| cx.global_mut::<Supervisor>().poke = true);
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    // Another single miss still does not restart.
    TRANSIENT_DOWN.store(true, Ordering::SeqCst);
    cx.update(|cx| cx.global_mut::<Supervisor>().poke = true);
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    cx.update(Supervisor::tick);
    cx.run_until_parked();

    assert_eq!(TRANSIENT_RESTARTS.load(Ordering::SeqCst), 0);
}

static MISSING_RESTARTS: AtomicUsize = AtomicUsize::new(0);

#[gpui::test]
fn missing_program_pauses_auto_heal_until_manual_retry(cx: &mut TestAppContext) {
    MISSING_RESTARTS.store(0, Ordering::SeqCst);

    cx.update(|cx| {
        Supervisor::fixture(cx, on(), silent_daemon);
        cx.global_mut::<Supervisor>().restart = |_| {
            MISSING_RESTARTS.fetch_add(1, Ordering::SeqCst);
            Err(crate::remote::Error::ProgramMissing.into())
        };
    });

    // Two misses trigger one auto-heal attempt, which fails with ProgramMissing.
    for _ in 0..2 {
        cx.update(|cx| cx.global_mut::<Supervisor>().poke = true);
        cx.update(Supervisor::tick);
        cx.run_until_parked();
    }
    cx.update(Supervisor::tick);
    cx.run_until_parked();
    assert_eq!(MISSING_RESTARTS.load(Ordering::SeqCst), 1);
    cx.update(|cx| {
        assert!(matches!(
            Supervisor::failure(cx).as_deref(),
            Some(crate::Error::RemoteControl(
                crate::remote::Error::ProgramMissing
            ))
        ));
    });

    // Further misses do not keep restarting while paused on ProgramMissing.
    for _ in 0..3 {
        cx.update(|cx| cx.global_mut::<Supervisor>().poke = true);
        cx.update(Supervisor::tick);
        cx.run_until_parked();
    }
    assert_eq!(MISSING_RESTARTS.load(Ordering::SeqCst), 1);
}
