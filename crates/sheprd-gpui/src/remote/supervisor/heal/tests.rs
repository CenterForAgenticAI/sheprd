use super::*;

#[test]
fn heals_only_after_consecutive_misses_and_resets_when_healthy() {
    let mut watcher = Watcher::default();
    let t0 = Instant::now();
    assert!(!watcher.should_heal(t0));

    watcher.note_miss(t0);
    assert!(!watcher.should_heal(t0));

    // One healthy poll clears a single transient miss.
    watcher.note_healthy();
    watcher.note_miss(t0 + Duration::from_secs(3));
    assert!(!watcher.should_heal(t0 + Duration::from_secs(3)));

    // Two consecutive misses trigger healing.
    watcher.note_miss(t0 + Duration::from_secs(6));
    assert!(watcher.should_heal(t0 + Duration::from_secs(6)));
}

#[test]
fn startup_grace_ignores_misses_while_newly_started_daemon_binds() {
    let mut watcher = Watcher::default();
    let t0 = Instant::now();
    watcher.note_reconciled(true, ReconcileKind::Config, false, t0);

    watcher.note_miss(t0 + Duration::from_secs(1));
    watcher.note_miss(t0 + Duration::from_secs(3));
    assert!(!watcher.should_heal(t0 + Duration::from_secs(4)));

    // Once grace elapses, two fresh misses trigger healing.
    watcher.note_miss(t0 + START_GRACE);
    assert!(!watcher.should_heal(t0 + START_GRACE));
    watcher.note_miss(t0 + START_GRACE + Duration::from_secs(3));
    assert!(watcher.should_heal(t0 + START_GRACE + Duration::from_secs(3)));
}

#[test]
fn backoff_doubles_up_to_cap_and_resets_after_recovery() {
    assert_eq!(backoff(1), Duration::from_secs(5));
    assert_eq!(backoff(2), Duration::from_secs(10));
    assert_eq!(backoff(3), Duration::from_secs(20));
    assert_eq!(backoff(4), Duration::from_secs(40));
    assert_eq!(backoff(5), Duration::from_secs(60));
    assert_eq!(backoff(10), Duration::from_secs(60));

    let mut watcher = Watcher::default();
    let mut now = Instant::now();

    // First outage triggers immediately after 2 misses.
    watcher.note_miss(now);
    watcher.note_miss(now);
    assert!(watcher.should_heal(now));
    assert_eq!(watcher.begin_heal(now), 1);
    watcher.note_reconciled(true, ReconcileKind::AutoHeal, false, now);

    // Daemon stays down past grace: must wait for 5s backoff, then second
    // attempt backs off to 10s.
    now += START_GRACE;
    watcher.note_miss(now);
    watcher.note_miss(now);
    assert!(watcher.should_heal(now));
    assert_eq!(watcher.begin_heal(now), 2);
    watcher.note_reconciled(false, ReconcileKind::AutoHeal, false, now);

    // Transient auto-heal failure does not pause, but respects 10s backoff.
    watcher.note_miss(now + Duration::from_secs(3));
    watcher.note_miss(now + Duration::from_secs(6));
    assert!(!watcher.should_heal(now + Duration::from_secs(9)));
    assert!(watcher.should_heal(now + Duration::from_secs(10)));

    // Recovery clears backoff back to attempt 1.
    watcher.note_healthy();
    now += Duration::from_secs(20);
    watcher.note_miss(now);
    watcher.note_miss(now);
    assert!(watcher.should_heal(now));
    assert_eq!(watcher.begin_heal(now), 1);
}

#[test]
fn config_failure_and_missing_program_pause_until_reset() {
    let mut watcher = Watcher::default();
    let now = Instant::now();

    watcher.note_reconciled(false, ReconcileKind::Config, false, now);
    watcher.note_miss(now);
    watcher.note_miss(now);
    assert!(!watcher.should_heal(now + Duration::from_secs(60)));

    watcher.reset();
    watcher.note_miss(now);
    watcher.note_miss(now);
    assert!(watcher.should_heal(now));
    watcher.begin_heal(now);

    watcher.note_reconciled(false, ReconcileKind::AutoHeal, true, now);
    watcher.note_miss(now + Duration::from_secs(60));
    watcher.note_miss(now + Duration::from_secs(65));
    assert!(!watcher.should_heal(now + Duration::from_secs(120)));
}

#[test]
fn healthy_polls_do_not_clear_pause_after_a_failed_settings_change() {
    let mut watcher = Watcher::default();
    let now = Instant::now();

    // A settings change failed before stopping the running daemon.
    watcher.note_reconciled(false, ReconcileKind::Config, false, now);
    // The old daemon keeps answering polls cleanly.
    watcher.note_healthy();
    // Later, the old daemon stops answering: the pause must remain in place
    // until Retry, Restart, or a new settings change clears it.
    watcher.note_miss(now + Duration::from_secs(5));
    watcher.note_miss(now + Duration::from_secs(8));
    assert!(!watcher.should_heal(now + Duration::from_secs(60)));

    watcher.reset();
    watcher.note_miss(now + Duration::from_secs(65));
    watcher.note_miss(now + Duration::from_secs(68));
    assert!(watcher.should_heal(now + Duration::from_secs(68)));
}
