#![allow(clippy::unwrap_used)]

use super::linux::{CloseGuard, opener_uri_allows_popup};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn close_guard_fires_once_across_close_and_destroy() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let (guard, trigger) = CloseGuard::arm(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    assert!(guard.is_armed());

    // Simulate WebKitGTK emitting both `close` and `destroy` for `window.close()`.
    let on_close = trigger.clone();
    on_close();
    trigger();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(!guard.is_armed());
}

#[test]
fn close_guard_disarms_on_drop_so_teardown_never_notifies() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let (guard, trigger) = CloseGuard::arm(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    drop(guard);

    // Dropping the native view emits `destroy`, which must not report a script close.
    trigger();
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn close_guard_explicit_disarm_is_idempotent() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let (guard, trigger) = CloseGuard::arm(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    guard.disarm();
    assert!(!guard.is_armed());
    trigger();
    drop(guard);
    trigger();
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn opener_uri_policy_blocks_local_preview_and_allows_web() {
    for allowed in [
        None,
        Some("https://app.example/login"),
        Some("http://localhost:3000/auth"),
        Some("about:blank"),
    ] {
        assert!(opener_uri_allows_popup(allowed), "{allowed:?}");
    }
    for denied in [
        Some("herdr-preview://localhost/index.html"),
        Some("http://herdr-preview.localhost/index.html"),
        Some("https://herdr-preview.localhost/app.html"),
    ] {
        assert!(!opener_uri_allows_popup(denied), "{denied:?}");
    }
}
