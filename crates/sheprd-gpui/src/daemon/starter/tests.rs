use super::*;

fn process(pid: u32, started: u64) -> Process {
    Process { pid, started }
}

fn record(daemon: Process, starter: Process) -> Record {
    Record { daemon, starter }
}

#[test]
fn a_daemon_whose_starter_quit_is_orphaned() {
    let daemon = process(100, 1_000);
    let gone = process(200, 900);
    let records = [record(daemon, gone)];
    assert!(starter_quit(&records, daemon, |p| p != gone));
    // While the instance that started it runs, its grants still apply.
    assert!(!starter_quit(&records, daemon, |_| true));
}

#[test]
fn a_reused_pid_is_not_the_starter_or_the_daemon() {
    let daemon = process(100, 1_000);
    let starter = process(200, 900);
    let records = [record(daemon, starter)];
    // Another process now holds the starter's pid: it did not start the daemon.
    let reused = process(200, 5_000);
    assert!(starter_quit(&records, daemon, |p| p == reused || p == daemon));
    // A daemon that reuses a recorded daemon's pid was started by someone else.
    assert!(!starter_quit(&records, process(100, 7_000), |_| false));
}

#[test]
fn a_daemon_nobody_recorded_is_not_orphaned() {
    // Started by the user in a terminal, or by a build without records.
    assert!(!starter_quit(&[], process(100, 1_000), |_| false));
}

#[test]
fn recording_replaces_the_pid_and_forgets_exited_daemons() {
    let old = record(process(100, 1_000), process(200, 900));
    let exited = record(process(101, 1_100), process(200, 900));
    let new = record(process(100, 3_000), process(300, 2_900));
    let records = recorded(vec![old, exited], new, |p| p != exited.daemon);
    assert_eq!(records, vec![new]);
}

#[test]
fn recording_keeps_the_newest_records() {
    let records: Vec<Record> = (0..LIMIT as u32 + 4)
        .map(|n| record(process(n + 1, 1), process(9_999, 1)))
        .collect();
    let new = record(process(5_000, 2), process(9_999, 1));
    let kept = recorded(records, new, |_| true);
    assert_eq!(kept.len(), LIMIT);
    assert_eq!(kept.last(), Some(&new));
    assert!(!kept.iter().any(|record| record.daemon.pid == 1));
}

#[test]
fn records_survive_a_round_trip_and_bad_lines_are_skipped() {
    let records = vec![
        record(process(100, 1_000), process(200, 900)),
        record(process(101, 1_001), process(201, 901)),
    ];
    let text = format(&records);
    assert_eq!(parse(&text), records);
    let damaged = format!("garbage\n1 2 3\n{text}-1 2 3 4\n99999999999 1 2 3\n");
    assert_eq!(parse(&damaged), records);
}

#[test]
fn record_and_check_against_the_state_directory() {
    let dir = tempfile::tempdir().unwrap();
    let records = vec![record(process(100, 1_000), process(200, 900))];
    write(dir.path(), &records).unwrap();
    assert_eq!(read(dir.path()), records);
    assert!(read(&dir.path().join("missing")).is_empty());
}

/// Windows starting daemons at once each keep their record (Greptile, #2155).
#[test]
fn concurrent_records_are_all_kept() {
    let dir = tempfile::tempdir().unwrap();
    let starter = process(9_999, 1);
    let writers: Vec<_> = (0..8u32)
        .map(|n| {
            let dir = dir.path().to_owned();
            std::thread::spawn(move || {
                let new = record(process(100 + n, 1), starter);
                update(&dir, |records| {
                    // Widen the window between reading and writing.
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    Some(recorded(records, new, |_| true))
                })
                .unwrap();
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let mut pids: Vec<u32> = read(dir.path()).iter().map(|r| r.daemon.pid).collect();
    pids.sort_unstable();
    assert_eq!(pids, (100..108).collect::<Vec<_>>());
    // No temporary file is left behind.
    let leftovers = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(leftovers, 0);
}

/// The running test process is found with its own start time, so a real
/// table tells a live starter from a reused pid.
#[test]
fn the_process_table_identifies_this_process() {
    let me = std::process::id();
    let table = start_times(&[me]);
    let found = super::process(&table, me).unwrap();
    assert!(alive(&table, found));
    assert!(!alive(
        &table,
        Process {
            started: found.started + 1,
            ..found
        }
    ));
}
