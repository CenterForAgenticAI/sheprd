#![cfg(all(feature = "server", unix))]
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::{
    net::TcpListener,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_sheprd-remote-control");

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
    panic!("sheprd-remote-control did not exit within {limit:?}");
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn spawn_remote_control(state_dir: &Path, port: u16, ignore_hup: bool) -> Child {
    let mut cmd = if ignore_hup {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", r#"trap '' HUP; exec "$@""#, "sh", BIN]);
        c
    } else {
        Command::new(BIN)
    };
    cmd.args(["serve", "--demo", "--state-dir"])
        .arg(state_dir)
        .args([
            "--bind",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--no-bonjour",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn sigterm_stops_remote_control_cleanly_and_nohup_preserves_sighup() {
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let control = sheprd_remote_control::control::address(dir.path());
    let mut child = spawn_remote_control(dir.path(), port, true);

    assert!(
        wait_for(Duration::from_secs(10), || control.exists()),
        "remote control daemon never opened its control socket"
    );

    // Under nohup (`SIGHUP` = `SIG_IGN`), SIGHUP leaves the daemon running.
    send_signal(child.id(), "-HUP");
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        child.try_wait().unwrap().is_none(),
        "remote control daemon should survive SIGHUP under nohup"
    );

    // SIGTERM triggers graceful shutdown, releases the control socket, and exits 0.
    send_signal(child.id(), "-TERM");
    let status = wait_exit(&mut child, Duration::from_secs(10));
    assert!(
        status.success(),
        "expected clean exit 0 on SIGTERM, got {status:?}"
    );
    assert!(
        !control.exists(),
        "control socket should be released on graceful SIGTERM shutdown"
    );
}
