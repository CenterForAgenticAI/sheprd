#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::{
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_sheprd-acp");

fn wait_for(limit: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn send_signal(pid: u32, sig: &str) {
    let status = Command::new("kill")
        .args([sig, &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success(), "kill {sig} {pid} failed");
}

fn wait_exit(child: &mut Child, limit: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("sheprd-acp daemon did not exit within {limit:?}");
}

fn spawn_daemon(state_dir: &Path, ignore_hup: bool) -> Child {
    let mut cmd = if ignore_hup {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", r#"trap '' HUP; exec "$@""#, "sh", BIN]);
        c
    } else {
        Command::new(BIN)
    };
    cmd.args(["daemon", "serve", "--state-dir"])
        .arg(state_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn daemon_status(state_dir: &Path) -> serde_json::Value {
    let out = Command::new(BIN)
        .args(["daemon", "status", "--json", "--state-dir"])
        .arg(state_dir)
        .output()
        .unwrap();
    assert!(out.status.success());
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn sighup_and_sigterm_record_graceful_shutdown_while_nohup_survives_sighup() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let mut child = spawn_daemon(&state, true);

    assert!(
        wait_for(Duration::from_secs(5), || {
            daemon_status(&state)
                .get("running")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
        }),
        "sheprd-acp daemon never became ready"
    );

    // Under nohup (`SIGHUP` ignored), SIGHUP must not stop the daemon.
    send_signal(child.id(), "-HUP");
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        child.try_wait().unwrap().is_none(),
        "sheprd-acp daemon should survive SIGHUP under nohup"
    );

    // SIGTERM exits cleanly with status 0.
    send_signal(child.id(), "-TERM");
    let status = wait_exit(&mut child, Duration::from_secs(5));
    assert!(
        status.success(),
        "expected clean exit 0 on SIGTERM, got {status:?}"
    );

    // Starting a second daemon reports `previous shutdown: graceful` (and if
    // SIGHUP is not ignored by the test runner, SIGHUP also shuts it down cleanly).
    let mut second = spawn_daemon(&state, false);
    assert!(wait_for(Duration::from_secs(5), || {
        daemon_status(&state)
            .get("running")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    }));
    let info = daemon_status(&state);
    assert_eq!(
        info.pointer("/info/last_shutdown_kind")
            .and_then(serde_json::Value::as_str),
        Some("graceful")
    );

    let stop_sig = if sheprd_client::signals::is_sighup_ignored() {
        "-TERM"
    } else {
        "-HUP"
    };
    send_signal(second.id(), stop_sig);
    let status = wait_exit(&mut second, Duration::from_secs(5));
    assert!(
        status.success(),
        "expected clean exit 0 on {stop_sig}, got {status:?}"
    );
}
