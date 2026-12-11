//! What each runner's output counts as.
use super::super::progress::{MAX_FAILURES, Progress};

fn read(output: &str) -> Progress {
    let mut progress = Progress::default();
    for line in output.lines() {
        progress.read(line);
    }
    progress
}

#[track_caller]
fn counts(output: &str, total: Option<u64>, done: [u64; 3], failures: &[&str]) {
    let progress = read(output);
    assert_eq!(progress.total, total, "{output}");
    assert_eq!(
        [progress.passed, progress.failed, progress.skipped],
        done,
        "{output}"
    );
    let failed: Vec<_> = progress.failures.iter().map(String::as_str).collect();
    assert_eq!(failed, failures, "{output}");
}

#[test]
fn cargo_test_adds_up_every_binary() {
    counts(
        "\nrunning 3 tests\ntest a::one ... ok\ntest a::two ... FAILED\n\
         test a::three ... ignored, needs a daemon\n\nfailures:\n\n---- a::two stdout ----\n\
         test result: FAILED. 1 passed; 1 failed; 1 ignored\n\nrunning 1 test\n\
         test src/lib.rs - f (line 3) - should panic ... ok\n",
        Some(4),
        [2, 1, 1],
        &["a::two"],
    );
}

#[test]
fn nextest_counts_a_failure_once_though_its_summary_repeats_it() {
    let output = "    Starting 4 tests across 2 binaries (1 test skipped)\n\
        \u{1b}[32;1m        PASS\u{1b}[0m [   0.012s] (1/4) crate a::one\n\
        \u{20}       FAIL [   0.020s] (2/4) crate a::two\n\
        \u{20}   running 1 test\n\
        \u{20}   test a::two ... FAILED\n\
        \u{20}    SIGABRT [   0.1s] crate a::three\n\
        \u{20}       LEAK [   0.2s] crate a::four\n\
        ------------\n\
        \u{20}    Summary [   0.3s] 4 tests run: 2 passed, 2 failed, 1 skipped\n\
        \u{20}       FAIL [   0.020s] (2/4) crate a::two\n";
    counts(
        output,
        Some(4),
        [2, 2, 0],
        &["crate a::three", "crate a::two"],
    );
    assert_eq!(read(output).share(), Some(100));
}

#[test]
fn pytest_reads_names_dots_and_parallel_workers() {
    counts(
        "collected 4 items / 1 deselected\ntests/a.py::test_x PASSED [ 33%]\n\
         tests/a.py::test_y[a b] FAILED [ 66%]\ntests/a.py::test_z SKIPPED (no net) [100%]\n\
         =========== short test summary info ============\nFAILED tests/a.py::test_y[a b]\n",
        Some(3),
        [1, 1, 1],
        &["tests/a.py::test_y[a b]"],
    );
    counts(
        "[gw0] [ 50%] PASSED tests/a.py::test_x\n[gw1] [100%] FAILED tests/a.py::test_y\n",
        None,
        [1, 1, 0],
        &["tests/a.py::test_y"],
    );
    let dots = read("tests/a.py ..Fs      [ 40%]");
    assert_eq!((dots.passed, dots.failed, dots.skipped), (2, 1, 1));
    assert_eq!(dots.share(), Some(40));
}

#[test]
fn quiet_pytest_names_its_failures_once_in_its_summary() {
    let output = "collected 4 items\n\ntests/a.py ..F                  [ 75%]\n\
         E                               [100%]\n\
         =========== FAILURES ===========\n____ test_y ____\n\
         ERROR    root:a.py:3 a captured log line\n\
         =========== short test summary info ============\n\
         FAILED tests/a.py::test_y[a b] - AssertionError: 1 - 2\n\
         ERROR tests/b.py::test_z\n\
         ========= 1 failed, 2 passed, 1 error in 0.12s =========\n\
         ERROR not a test\n";
    counts(
        output,
        Some(4),
        [2, 2, 0],
        &["tests/a.py::test_y[a b]", "tests/b.py::test_z"],
    );
}

#[test]
fn other_runners_name_what_failed() {
    counts(
        "Test Case '-[App.FooTests testA]' started.\n\
         Test Case '-[App.FooTests testA]' passed (0.001 seconds).\n\
         Test Case '-[App.FooTests testB]' failed (0.002 seconds).\n\
         ✔ Test \"joins a fleet\" passed after 0.001 seconds.\n\
         ✘ Test leaves() failed after 0.001 seconds with 1 issue.\n",
        None,
        [2, 2, 0],
        &["-[App.FooTests testB]", "leaves()"],
    );
    counts(
        "=== RUN   TestA\n--- PASS: TestA (0.00s)\n--- FAIL: TestB (0.01s)\n    --- SKIP: TestB/c (0.00s)\n",
        None,
        [1, 1, 1],
        &["TestB"],
    );
    counts(
        "ChatTest > sends a prompt PASSED\nChatTest > sends a file FAILED\n",
        None,
        [1, 1, 0],
        &["ChatTest > sends a file"],
    );
    counts(
        "  ✓ adds (2 ms)\n  ✕ removes (3 ms)\n  ○ skipped later\n",
        None,
        [1, 1, 1],
        &["removes"],
    );
}

#[test]
fn other_output_counts_nothing_and_names_are_bounded() {
    assert_eq!(
        read("   Compiling serde v1.0\nwarning: unused\nerror[E0425]: no such name\nall passed\n"),
        Progress::default()
    );
    let many: String = (0..50).map(|n| format!("test t{n} ... FAILED\n")).collect();
    let progress = read(&many);
    assert_eq!(progress.failed, 50);
    assert_eq!(progress.failures.len(), MAX_FAILURES);
    assert_eq!(progress.share(), None);
}
