//! A state Herdr did not take is sent again, as the chat may stay in it for
//! hours with nothing else to correct the pane.

use super::*;
use std::os::unix::net::UnixListener;

/// A fake API that refuses the first `failures` agent reports, and the
/// states it is sent, refused ones included.
fn fake(
    failures: usize,
) -> (
    crossbeam_channel::Receiver<String>,
    Reporter,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (sender, states) = crossbeam_channel::unbounded();
    thread::spawn(move || {
        let mut reports = 0;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let id = &request["id"];
            let mut answer = json!({"id": id, "result": {"type": "ok"}});
            if request["method"] == "pane.report_agent" {
                reports += 1;
                if reports <= failures {
                    answer = json!({"id": id, "error": {"code": "busy"}});
                }
                let state = request["params"]["state"].as_str().unwrap().to_owned();
                sender.send(state).unwrap();
            }
            writeln!(stream, "{answer}").unwrap();
        }
    });
    let reporter = Reporter::start(
        Target {
            pane: "p_1".to_owned(),
            socket,
        },
        "Claude".to_owned(),
        None,
    )
    .unwrap();
    (states, reporter, dir)
}

#[test]
fn a_refused_state_is_sent_until_herdr_takes_it() {
    let (states, reporter, _dir) = fake(1);
    reporter.handle().report(Standing::Idle);
    let next = || states.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!([next(), next()], ["idle", "idle"]);
    // Taken, it is not sent again.
    assert!(
        states
            .recv_timeout(RETRY + Duration::from_millis(500))
            .is_err()
    );
    reporter.close();
}

#[test]
fn a_newer_state_replaces_one_still_waiting() {
    let (states, reporter, _dir) = fake(1);
    reporter.handle().report(Standing::Working);
    let next = || states.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(next(), "working");
    reporter.handle().report(Standing::Idle);
    assert_eq!(next(), "idle");
    assert!(
        states
            .recv_timeout(RETRY + Duration::from_millis(500))
            .is_err()
    );
    reporter.close();
}

#[test]
fn failures_and_sign_ins_wait_on_the_person() {
    for standing in [Standing::Asking, Standing::Failed, Standing::SignIn] {
        assert_eq!(state(standing), AgentStatus::Blocked, "{standing:?}");
    }
    for standing in [Standing::Starting, Standing::Idle, Standing::Exited] {
        assert_eq!(state(standing), AgentStatus::Idle, "{standing:?}");
    }
    assert_eq!(state(Standing::Working), AgentStatus::Working);
}
