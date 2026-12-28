#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::{
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_sheprd-machine-broker");

fn wait_for(limit: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        // Short, so a signal also reaches a broker that only just listens.
        std::thread::sleep(Duration::from_millis(1));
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
    panic!("broker did not exit within {limit:?}");
}

fn spawn_broker(socket: &Path, ignore_hup: bool) -> Child {
    let mut cmd = if ignore_hup {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", r#"trap '' HUP; exec "$@""#, "sh", BIN]);
        c
    } else {
        Command::new(BIN)
    };
    cmd.args(["serve", "--socket"])
        .arg(socket)
        .args(["--tokens"])
        .arg(socket.with_file_name("tokens.json"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn sigterm_and_sigint_shut_down_broker_cleanly_and_remove_socket() {
    for sig in ["-TERM", "-INT"] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("run").join("broker.sock");
        let mut child = spawn_broker(&socket, false);

        assert!(
            wait_for(Duration::from_secs(5), || UnixStream::connect(&socket)
                .is_ok()),
            "broker socket never became ready for {sig}"
        );

        send_signal(child.id(), sig);
        let status = wait_exit(&mut child, Duration::from_secs(5));
        assert!(
            status.success(),
            "expected clean exit 0 on {sig}, got {status:?}"
        );
        assert!(
            !socket.exists(),
            "broker socket should be removed on clean shutdown ({sig})"
        );
    }
}

#[test]
fn sighup_shuts_down_unless_ignored_like_nohup() {
    // Under nohup (`SIGHUP` = `SIG_IGN`), SIGHUP must leave the broker running.
    {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("run").join("broker.sock");
        let mut child = spawn_broker(&socket, true);

        assert!(wait_for(Duration::from_secs(5), || {
            UnixStream::connect(&socket).is_ok()
        }));

        send_signal(child.id(), "-HUP");
        std::thread::sleep(Duration::from_millis(150));
        assert!(
            child.try_wait().unwrap().is_none(),
            "broker should ignore SIGHUP when started under nohup"
        );
        assert!(UnixStream::connect(&socket).is_ok());

        send_signal(child.id(), "-TERM");
        let status = wait_exit(&mut child, Duration::from_secs(5));
        assert!(
            status.success(),
            "expected clean exit 0 on SIGTERM, got {status:?}"
        );
        assert!(!socket.exists());
    }

    // Without nohup (when parent did not already ignore SIGHUP), SIGHUP shuts
    // down cleanly and removes the socket.
    if !sheprd_client::signals::is_sighup_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("run").join("broker.sock");
        let mut child = spawn_broker(&socket, false);

        assert!(wait_for(Duration::from_secs(5), || {
            UnixStream::connect(&socket).is_ok()
        }));

        send_signal(child.id(), "-HUP");
        let status = wait_exit(&mut child, Duration::from_secs(5));
        assert!(
            status.success(),
            "expected clean exit 0 on SIGHUP, got {status:?}"
        );
        assert!(!socket.exists());
    }
}
