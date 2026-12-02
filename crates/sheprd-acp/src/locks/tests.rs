#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn parses_auto_hooks_from_locks_table_only() {
    assert_eq!(
        parse_auto_hooks_toml("[locks]\nauto_hooks = true\n"),
        Some(true)
    );
    assert_eq!(
        parse_auto_hooks_toml(
            "[other]\nauto_hooks = true\n[locks]\nauto_hooks = false # comment\n"
        ),
        Some(false)
    );
    assert_eq!(parse_auto_hooks_toml("[other]\nauto_hooks = true\n"), None);

    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("local.toml");
    let managed = dir.path().join("managed.toml");
    std::fs::write(&managed, "[locks]\nauto_hooks = false\n").unwrap();
    assert!(!parse_auto_hooks_from_files(&local, &managed));
    std::fs::write(&local, "[locks]\nauto_hooks = true\n").unwrap();
    assert!(parse_auto_hooks_from_files(&local, &managed));
}

#[test]
fn release_turn_completes_before_next_turn_can_start() {
    let events = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    let worker_events = Arc::clone(&events);
    let releaser = TurnLockReleaser::start_with(move || {
        thread::sleep(Duration::from_millis(25));
        worker_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push("released");
    })
    .unwrap();
    let handle = releaser.handle();

    handle.release_turn();
    events
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push("next_turn_lock_acquired");

    assert_eq!(
        *events.lock().unwrap_or_else(PoisonError::into_inner),
        vec!["released", "next_turn_lock_acquired"]
    );
    releaser.close();
}
