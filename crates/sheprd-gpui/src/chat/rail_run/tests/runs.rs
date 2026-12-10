//! Commands really run, showing in a worktree's panels.
use super::super::{Report, board::Board, run_on};
use crate::{chat::pull_requests::Error, cli::control::ChatRailRun};
use sheprd_chat_protocol::{RailComponent, RailListItem, worktree_rail};
use std::{
    io::{self, Write},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Sink {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

fn shell(name: &str, script: &str) -> ChatRailRun {
    ChatRailRun {
        name: Some(name.into()),
        id: "tests".into(),
        title: "Tests".into(),
        worktree: true,
        command: ["/bin/sh", "-c", script].map(Into::into).to_vec(),
    }
}

fn show(dir: &Path, run: &ChatRailRun) -> (Report, String, String) {
    let (out, err) = (Sink::default(), Sink::default());
    let board = Board::worktree_in(dir.join("rail"), dir.to_owned());
    let report = run_on(run, Ok(board), Box::new(out.clone()), Box::new(err.clone()));
    (report, out.text(), err.text())
}

fn rows(dir: &Path) -> Vec<RailListItem> {
    let root = worktree_rail::resolve_worktree_root(dir);
    let panels = worktree_rail::list_in(&dir.join("rail"), &root).unwrap();
    let Some(RailComponent::List { items, .. }) =
        panels.first().and_then(|entry| entry.panel.body.first())
    else {
        return Vec::new();
    };
    items.clone()
}

#[test]
fn output_and_status_pass_through_and_each_check_gets_its_row() {
    let dir = tempfile::tempdir().unwrap();
    let (report, out, err) = show(
        dir.path(),
        &shell(
            "good",
            "printf 'running 1 test\\ntest a ... ok\\nno newline'; echo oops >&2",
        ),
    );
    assert_eq!(report.status, 0);
    assert!(report.hidden.is_none());
    assert_eq!(out, "running 1 test\ntest a ... ok\nno newline");
    assert_eq!(err, "oops\n");
    let (report, ..) = show(dir.path(), &shell("bad", "exit 101"));
    assert_eq!(report.status, 101);
    assert_eq!(report.json()["result"], "failed");
    let words: Vec<_> = rows(dir.path())
        .into_iter()
        .map(|row| (row.title, row.badge.unwrap().text))
        .collect();
    assert_eq!(
        words,
        [("good", "passed"), ("bad", "failed")].map(|(a, b)| (a.to_owned(), b.to_owned()))
    );
}

#[test]
fn the_panel_follows_a_command_that_still_runs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_owned();
    let run = shell(
        "slow",
        "echo 'running 2 tests'; echo 'test a ... ok'; until [ -e \"$0\" ]; do sleep 0.05; done",
    );
    let go = dir.path().join("go");
    let mut run = run;
    run.command.push(go.clone().into());
    let runner = std::thread::spawn(move || show(&path, &run).0.status);
    let deadline = Instant::now() + Duration::from_secs(20);
    while rows(dir.path()).first().and_then(|row| row.spark) != Some(50) {
        assert!(Instant::now() < deadline, "{:?}", rows(dir.path()));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(rows(dir.path())[0].badge.as_ref().unwrap().text, "running");
    std::fs::write(go, "").unwrap();
    assert_eq!(runner.join().unwrap(), 0);
    assert_eq!(rows(dir.path())[0].badge.as_ref().unwrap().text, "passed");
}

#[test]
fn checks_side_by_side_keep_each_others_rows() {
    let dir = tempfile::tempdir().unwrap();
    // Nothing made beforehand: the very first panels on a host count too.
    assert!(!dir.path().join("rail").exists());
    std::thread::scope(|scope| {
        for n in 0..8 {
            let dir = dir.path();
            scope.spawn(move || show(dir, &shell(&format!("c{n}"), "exit 0")));
        }
    });
    let rows = rows(dir.path());
    assert_eq!(rows.len(), 8);
    assert!(
        rows.iter()
            .all(|row| row.badge.as_ref().unwrap().text == "passed")
    );
}

#[test]
fn a_killed_command_is_stopped_and_a_crashed_or_missing_one_failed() {
    let dir = tempfile::tempdir().unwrap();
    let (report, ..) = show(dir.path(), &shell("killed", "kill -TERM $$"));
    assert_eq!(
        (report.status, report.json()["result"].as_str()),
        (143, Some("stopped"))
    );
    let (report, ..) = show(dir.path(), &shell("crashed", "kill -ABRT $$"));
    assert_eq!(
        (report.status, report.json()["result"].as_str()),
        (134, Some("failed"))
    );
    let mut run = shell("missing", "");
    run.command = vec!["/nonexistent/runner".into()];
    let (report, ..) = show(dir.path(), &run);
    assert_eq!(report.status, 127);
    assert!(report.error.is_some());
    assert_eq!(rows(dir.path())[2].badge.as_ref().unwrap().text, "failed");
}

#[test]
fn a_command_runs_without_a_chat_and_past_what_it_left_behind() {
    let started = Instant::now();
    let out = Sink::default();
    let report = run_on(
        &shell("left", "echo done; sleep 30 & exit 3"),
        Err(Error::NoChat),
        Box::new(out.clone()),
        Box::new(io::sink()),
    );
    assert_eq!(report.status, 3);
    assert!(matches!(report.hidden, Some(Error::NoChat)));
    assert_eq!(report.json()["shown"], false);
    assert_eq!(out.text(), "done\n");
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// A command with a worker of its own, which writes its id to `file`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn with_worker(file: &Path) -> (std::process::Child, i32) {
    let mut run = shell(
        "worker",
        "sleep 60 & echo $! > \"$0.new\"; mv \"$0.new\" \"$0\"; wait; :",
    );
    run.command.push(file.into());
    let child = super::super::spawn(&run.command).unwrap();
    wait_for(|| file.exists());
    let worker = std::fs::read_to_string(file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    (child, worker)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[track_caller]
fn wait_for(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(45);
    while !done() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn gone(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_err()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn stopping_a_command_ends_its_workers_and_signals_nothing_after() {
    use super::super::signals::Group;
    use nix::sys::signal::Signal;
    let stop = |signal: Signal| {
        let dir = tempfile::tempdir().unwrap();
        let (mut child, worker) = with_worker(&dir.path().join("pid"));
        let group = Group::of(&child);
        group.forward(signal);
        group.wait(&mut child).unwrap();
        assert!(group.end(), "{signal}");
        // A shell starts background workers deaf to SIGINT; they end too.
        wait_for(|| gone(worker));
    };
    // A thread each: commands inherit the signals a group holds back.
    std::thread::scope(|scope| {
        scope.spawn(|| stop(Signal::SIGTERM));
        scope.spawn(|| stop(Signal::SIGINT));
        scope.spawn(|| {
            let mut child = super::super::spawn(&["/usr/bin/true".into()]).unwrap();
            let group = Group::of(&child);
            assert!(group.wait(&mut child).unwrap().success());
            group.forward(Signal::SIGTERM);
            assert!(!group.end(), "the command was over");
        });
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_command_ends_with_the_process_that_ran_it() {
    use super::super::signals::Group;
    let dir = tempfile::tempdir().unwrap();
    let (mut child, worker) = with_worker(&dir.path().join("pid"));
    // Closes the guard's pipe, as this process being killed would.
    drop(Group::of(&child));
    child.wait().unwrap();
    wait_for(|| gone(worker));
}
