use super::*;

#[test]
fn proc_files_are_parsed() {
    let status = "Name:\tsheprd-relay\nVmRSS:\t   12345 kB\nThreads:\t9\n";
    assert_eq!(field(status, "VmRSS:"), Some(12_345));
    assert_eq!(field(status, "Threads:"), Some(9));
    assert_eq!(field(status, "VmSwap:"), None);
    // A process's name may hold spaces and a bracket.
    let stat = "42 (a b) c) S 1 42 42 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 9 0";
    assert_eq!(cpu_seconds(stat), Some(3.0));
    assert_eq!(cpu_seconds("nonsense"), None);
    let limits = "Limit  Soft Limit  Hard Limit  Units\nMax open files  1024  4096  files\n";
    assert_eq!(max_fds(limits), Some(1024));
    assert_eq!(max_fds("Max open files  unlimited  unlimited  files"), None);
}

#[test]
fn an_unknown_number_has_no_series() {
    let none = Process::default();
    assert_eq!(none.render(), "");
    let some = Process {
        threads: Some(3),
        ..none
    };
    assert_eq!(
        some.render(),
        "# HELP process_threads Threads running now.\n\
         # TYPE process_threads gauge\nprocess_threads 3\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn this_process_has_every_number() {
    let now = Process::now();
    assert!(now.cpu_seconds.is_some());
    assert!(now.open_fds.is_some_and(|open| open > 0));
    assert!(now.resident_bytes.is_some_and(|bytes| bytes > 0));
    assert!(now.threads.is_some_and(|threads| threads > 0));
}
