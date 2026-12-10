use super::*;

fn entry(name: &str, dest: &str, generation: u64) -> Entry {
    Entry {
        device: DeviceId("phone".into()),
        name: name.into(),
        workspace: Some("w1".into()),
        worktree: Some("/app".into()),
        dest: dest.into(),
        generation,
        written: 0,
    }
}

#[test]
fn writes_overlap_when_one_changes_what_the_other_left() {
    for (first, second, overlaps) in [
        (("A", "env-file:.env"), ("A", "env-file:.env"), true),
        // Two lines of one file.
        (("A", "env-file:.env"), ("B", "env-file:.env"), false),
        (("A", "env-file:.env"), ("A", "env-file:.env.local"), false),
        // A whole file takes everything in it, whatever the key.
        (("A", "file:key"), ("B", "file:key"), true),
        (("A", "file:.env"), ("B", "env-file:.env"), true),
        (("A", "file:key"), ("A", "file:other"), false),
        (("A", "keychain:svc"), ("B", "keychain:svc"), false),
        (("A", "keychain:key"), ("A", "file:key"), false),
    ] {
        let (a, b) = (entry(first.0, first.1, 1), entry(second.0, second.1, 2));
        assert_eq!(a.overlaps(&b), overlaps, "{first:?} {second:?}");
        assert_eq!(b.overlaps(&a), overlaps, "{second:?} {first:?}");
    }
    let mut elsewhere = entry("A", "file:key", 2);
    elsewhere.worktree = Some("/other".into());
    assert!(!entry("A", "file:key", 1).overlaps(&elsewhere));
}

#[test]
fn generations_survive_a_restart_and_a_damaged_record_is_not_started_over() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Ledger::load(dir.path()).unwrap().reserve().unwrap(), 1);
    assert_eq!(Ledger::load(dir.path()).unwrap().reserve().unwrap(), 2);
    std::fs::write(dir.path().join("held.json"), "{").unwrap();
    assert!(matches!(
        Ledger::load(dir.path()),
        Err(Error::Unreadable(_))
    ));
}
