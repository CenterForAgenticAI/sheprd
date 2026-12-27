#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::{
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_sheprd-automate");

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
    panic!("sheprd-automate did not exit within {limit:?}");
}

fn spawn_automate(home: &Path, ignore_hup: bool) -> Child {
    let state = home.join("state");
    let config = home.join("config");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(&config).unwrap();

    let mut cmd = if ignore_hup {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", r#"trap '' HUP; exec "$@""#, "sh", BIN]);
        c
    } else {
        Command::new(BIN)
    };
    cmd.arg("serve")
        .env("HOME", home)
        .env("XDG_STATE_HOME", &state)
        .env("XDG_CONFIG_HOME", &config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn daemon_running(home: &Path) -> bool {
    let state = home.join("state");
    let config = home.join("config");
    let out = Command::new(BIN)
        .args(["status", "--json"])
        .env("HOME", home)
        .env("XDG_STATE_HOME", &state)
        .env("XDG_CONFIG_HOME", &config)
        .output()
        .unwrap();
    if !out.status.success() {
        return false;
    }
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    value
        .get("daemon")
        .and_then(|d| d.get("running"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

#[test]
fn sigterm_stops_automate_daemon_cleanly_and_nohup_preserves_sighup() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = spawn_automate(dir.path(), true);

    assert!(
        wait_for(Duration::from_secs(10), || daemon_running(dir.path())),
        "sheprd-automate never reported running"
    );

    // Under nohup (`SIGHUP` ignored), SIGHUP must not stop the daemon.
    send_signal(child.id(), "-HUP");
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        child.try_wait().unwrap().is_none(),
        "sheprd-automate should survive SIGHUP under nohup"
    );

    // SIGTERM exits cleanly with status 0 and clears its daemon heartbeat.
    send_signal(child.id(), "-TERM");
    let status = wait_exit(&mut child, Duration::from_secs(10));
    assert!(
        status.success(),
        "expected clean exit 0 on SIGTERM, got {status:?}"
    );
    assert!(!daemon_running(dir.path()));
}
