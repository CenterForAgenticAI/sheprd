use super::*;
use std::time::Duration;

const POLL: &str = "crates/sheprd-gpui/src/poll.rs";
const CHAT: &str = "crates/sheprd-gpui/src/chat.rs";

#[test]
fn a_feature_is_the_crate_and_file_that_asked() {
    for (file, expected) in [
        ("crates/sheprd-gpui/src/chat/link.rs", "gpui/chat/link"),
        (r"crates\sheprd-gpui\src\chat\link.rs", "gpui/chat/link"),
        (
            "/home/me/src/app/crates/sheprd-usage/src/probe.rs",
            "usage/probe",
        ),
        ("crates/other/src/lib.rs", "other/lib"),
        ("build.rs", "build"),
    ] {
        assert_eq!(feature(file), expected, "{file}");
    }
    assert_eq!(Origin::here().to_string(), "client/ssh/calls/tests");
}

#[test]
fn counts_are_kept_apart_by_host_and_feature() {
    let start = Instant::now();
    let mut calls = Calls::new(start);
    calls.record("a", POLL, Outcome::Connected, start);
    calls.record("a", POLL, Outcome::Failed, start);
    calls.record("a", CHAT, Outcome::Connected, start);
    calls.record("b", POLL, Outcome::Unknown, start);
    let mut counts = calls.snapshot(start);
    counts.sort_by(|a, b| (&a.target, &a.feature).cmp(&(&b.target, &b.feature)));
    let seen: Vec<_> = counts
        .iter()
        .map(|c| {
            (
                c.target.as_str(),
                c.feature.as_str(),
                c.total,
                c.failed,
                c.unknown,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("a", "gpui/chat", 1, 0, 0),
            ("a", "gpui/poll", 2, 1, 0),
            ("b", "gpui/poll", 1, 0, 1),
        ]
    );
}

#[test]
fn the_recent_count_forgets_after_a_minute_and_the_total_does_not() {
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let mut calls = Calls::new(start);
    let seen = |calls: &mut Calls, seconds| {
        let count = calls.snapshot(at(seconds)).remove(0);
        (count.last_minute, count.total)
    };
    calls.record("a", POLL, Outcome::Connected, at(0));
    calls.record("a", POLL, Outcome::Connected, at(30));
    assert_eq!(seen(&mut calls, 54), (2, 2));
    assert_eq!(seen(&mut calls, 60), (1, 2));
    assert_eq!(seen(&mut calls, 90), (0, 2));
    // A long silence leaves nothing behind in any slot.
    calls.record("a", POLL, Outcome::Connected, at(100_000));
    assert_eq!(seen(&mut calls, 100_001), (1, 3));
}

#[test]
fn a_full_table_drops_the_quietest_entry() {
    let start = Instant::now();
    let later = start + Duration::from_secs(60);
    let mut calls = Calls::new(start);
    calls.record("quiet", POLL, Outcome::Connected, start);
    for host in 1..MAX_ENTRIES {
        calls.record(&host.to_string(), POLL, Outcome::Connected, later);
    }
    // Reading the counts makes no entry look busier than it was.
    calls.snapshot(later);
    // One already listed takes no room.
    calls.record("1", POLL, Outcome::Connected, later);
    assert!(calls.counts.contains_key(&("quiet".to_owned(), POLL)));
    calls.record("new", POLL, Outcome::Connected, later);
    assert_eq!(calls.counts.len(), MAX_ENTRIES);
    assert!(!calls.counts.contains_key(&("quiet".to_owned(), POLL)));
    assert!(calls.counts.contains_key(&("new".to_owned(), POLL)));
}

#[cfg(unix)]
#[test]
fn a_command_is_counted_for_the_code_that_asked_for_it() {
    // Refused before any connection, so no `ssh` runs.
    let result = crate::ssh::shared_script_command_until(
        "calls-test.invalid",
        "true",
        crate::SshLane::Quick,
        Instant::now(),
        || true,
    );
    assert!(result.is_err());
    let counts = snapshot();
    let count = counts
        .iter()
        .find(|count| count.target == "calls-test.invalid")
        .unwrap();
    assert_eq!(count.feature, "client/ssh/calls/tests");
    assert_eq!((count.last_minute, count.total, count.failed), (1, 1, 1));
}

#[test]
fn a_command_with_a_connection_of_its_own_is_not_called_connected() {
    let target = "calls-direct.invalid";
    crate::script_command(target, "true").unwrap();
    crate::powershell_command(target, "exit").unwrap();
    crate::serve_command(target, 1, "name", "true").unwrap();
    let counts = snapshot();
    let count = counts.iter().find(|count| count.target == target).unwrap();
    assert_eq!(count.feature, "client/ssh/calls/tests");
    assert_eq!((count.total, count.failed, count.unknown), (3, 0, 3));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn delivered_files_count_for_whoever_sent_them() {
    // The reserved name resolves nowhere, so `ssh` ends without connecting.
    let target = "calls-deliver.invalid";
    let file = tempfile::NamedTempFile::new().unwrap();
    let result = crate::deliver_to_host(
        target,
        &[file.path().to_owned()],
        &crate::DeliveryDestination::Inbox,
        &false.into(),
        |_, _| {},
    );
    assert!(result.is_err());
    let counts = snapshot();
    let count = counts.iter().find(|count| count.target == target).unwrap();
    assert_eq!(count.feature, "client/ssh/calls/tests");
    assert!(count.unknown > 0);
}
