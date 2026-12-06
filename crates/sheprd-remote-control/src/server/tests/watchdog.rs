//! Self-health watchdog and startup overlap tests for `sheprd-remote-control`.

use crate::server::watchdog::{self, FAILURES_BEFORE_EXIT, check_health, watch_loop};
use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[test]
fn transient_failures_reset_after_a_healthy_probe() {
    let mut outcomes = [
        Err(watchdog::Error::Control),
        Err(watchdog::Error::Control),
        Ok(()),
        Err(watchdog::Error::Runtime),
        Err(watchdog::Error::Runtime),
        Ok(()),
    ]
    .into_iter();
    let mut remaining = outcomes.len();
    let mut fired = None;
    watch_loop(
        FAILURES_BEFORE_EXIT,
        || {
            if remaining == 0 {
                return false;
            }
            remaining -= 1;
            true
        },
        || false,
        || outcomes.next().unwrap(),
        |failure| fired = Some(failure),
    );
    assert_eq!(fired, None);
}

#[test]
fn sustained_failures_trigger_unhealthy_exit_at_threshold() {
    let mut probes = 0;
    let mut fired = None;
    watch_loop(
        FAILURES_BEFORE_EXIT,
        || true,
        || false,
        || {
            probes += 1;
            Err(watchdog::Error::HttpsListener)
        },
        |failure| fired = Some(failure),
    );
    assert_eq!(probes, FAILURES_BEFORE_EXIT);
    assert_eq!(fired, Some(watchdog::Error::HttpsListener));
}

#[test]
fn requested_shutdown_suppresses_unhealthy_exit() {
    let stopped = Cell::new(false);
    let mut fired = None;
    let mut probes = 0;
    watch_loop(
        2,
        || true,
        || stopped.get(),
        || {
            probes += 1;
            if probes == 2 {
                stopped.set(true);
            }
            Err(watchdog::Error::Control)
        },
        |failure| fired = Some(failure),
    );
    assert_eq!(probes, 2);
    assert_eq!(fired, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_health_check_detects_control_and_listener_failures_without_marking_sheprd_open() {
    let dir = tempfile::tempdir().unwrap();
    let state = crate::web::tests::state(dir.path());
    let (stop, _) = tokio::sync::watch::channel(false);
    let control_alive = super::control::serve(dir.path(), state.clone(), stop).unwrap();
    let https_alive = AtomicBool::new(true);
    let address = crate::control::address(dir.path());
    let handle = tokio::runtime::Handle::current();

    let result = tokio::task::spawn_blocking({
        let address = address.clone();
        let handle = handle.clone();
        let control_alive = control_alive.clone();
        move || {
            let healthy = check_health(
                &https_alive,
                &control_alive,
                &handle,
                &address,
                Duration::from_secs(2),
            );
            https_alive.store(false, Ordering::Release);
            let https_down = check_health(
                &https_alive,
                &control_alive,
                &handle,
                &address,
                Duration::from_secs(2),
            );
            https_alive.store(true, Ordering::Release);
            control_alive.store(false, Ordering::Release);
            let control_thread_down = check_health(
                &https_alive,
                &control_alive,
                &handle,
                &address,
                Duration::from_secs(2),
            );
            control_alive.store(true, Ordering::Release);
            // On Unix, unlinking the socket file makes the control endpoint
            // unreachable while the listener thread is still alive. On Windows,
            // named pipes have no file to unlink while the server handle lives,
            // so probe an unbound control endpoint path instead.
            #[cfg(unix)]
            let unreachable_address = {
                crate::control::release(dir.path());
                address.clone()
            };
            #[cfg(not(unix))]
            let unreachable_address = crate::control::address(&dir.path().join("missing"));
            let socket_gone = check_health(
                &https_alive,
                &control_alive,
                &handle,
                &unreachable_address,
                Duration::from_secs(2),
            );
            (healthy, https_down, control_thread_down, socket_gone)
        }
    })
    .await
    .unwrap();

    assert_eq!(result.0, Ok(()));
    assert_eq!(result.1, Err(watchdog::Error::HttpsListener));
    assert_eq!(result.2, Err(watchdog::Error::Control));
    assert_eq!(result.3, Err(watchdog::Error::Control));
    // Side-effect-free probe must never trick the daemon into thinking Sheprd is open.
    assert!(!state.changes.open());
}

#[tokio::test]
async fn startup_waits_for_an_exiting_daemon_before_giving_up() {
    let mut checks = 0_u32;
    let mut waits = 0_u32;
    let still_serving = super::wait_for_other_daemon(
        5,
        || {
            checks += 1;
            let serving = checks < 3;
            async move { serving }
        },
        || {
            waits += 1;
            async {}
        },
    )
    .await;
    assert!(!still_serving);
    assert_eq!(checks, 3);
    assert_eq!(waits, 2);

    let mut checks = 0_u32;
    let mut waits = 0_u32;
    let still_serving = super::wait_for_other_daemon(
        4,
        || {
            checks += 1;
            async { true }
        },
        || {
            waits += 1;
            async {}
        },
    )
    .await;
    assert!(still_serving);
    assert_eq!(checks, 4);
    assert_eq!(waits, 3);
}
