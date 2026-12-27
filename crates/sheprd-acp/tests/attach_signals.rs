#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A stop signal must leave the person's own terminal usable, whichever view
//! of `sheprd-acp attach` it arrives in.

use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ExitStatus},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use rustix::{
    fs::{Mode, OFlags},
    pty::OpenptFlags,
    termios::{LocalModes, Winsize},
};
use sheprd_client::new_command;

const BIN: &str = env!("CARGO_BIN_EXE_sheprd-acp");

/// Stops the isolated daemon even if an assertion panics.
struct DaemonCleanup(PathBuf);

impl Drop for DaemonCleanup {
    fn drop(&mut self) {
        let _ = new_command(BIN)
            .args(["daemon", "stop", "--state-dir"])
            .arg(&self.0)
            .output();
    }
}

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

fn wait_exit(child: &mut Child, limit: Duration) -> ExitStatus {
    let mut status = None;
    wait_for(limit, || {
        status = child.try_wait().unwrap();
        status.is_some()
    });
    status.unwrap_or_else(|| {
        let _ = child.kill();
        let _ = child.wait();
        panic!("attach did not exit within {limit:?}");
    })
}

fn new_shell(state_dir: &Path, cwd: &Path) -> String {
    let output = new_command(BIN)
        .args(["new", "sh", "--cwd"])
        .arg(cwd)
        .args(["--no-attach", "--json", "--state-dir"])
        .arg(state_dir)
        .args(["--", "/bin/sh", "+m", "-s"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "new sh failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let created: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    created["id"].as_str().unwrap().to_owned()
}

fn open_terminal() -> (File, File) {
    let master = rustix::pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    rustix::pty::grantpt(&master).unwrap();
    rustix::pty::unlockpt(&master).unwrap();
    let path = rustix::pty::ptsname(&master, Vec::new()).unwrap();
    let slave = rustix::fs::open(
        path.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .unwrap();
    rustix::termios::tcsetwinsize(
        &slave,
        Winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
    (File::from(master), File::from(slave))
}

fn is_raw(terminal: &File) -> bool {
    !rustix::termios::tcgetattr(terminal)
        .unwrap()
        .local_modes
        .contains(LocalModes::ICANON)
}

#[test]
fn sigterm_in_copy_mode_detaches_and_restores_the_terminal() {
    // macOS limits Unix socket paths to 104 bytes, which `$TMPDIR` exceeds.
    let tmp = tempfile::Builder::new()
        .prefix("s-")
        .tempdir_in("/tmp")
        .unwrap();
    let state_dir = tmp.path().join("d");
    let _cleanup = DaemonCleanup(state_dir.clone());
    let shell = new_shell(&state_dir, tmp.path());

    let (mut master, slave) = open_terminal();
    assert!(!is_raw(&slave));
    let mut attach = new_command(BIN)
        .args(["attach", &shell, "--state-dir"])
        .arg(&state_dir)
        .env("TERM", "xterm-256color")
        .env_remove("SHEPRD_PREFIX")
        .stdin(slave.try_clone().unwrap())
        .stdout(slave.try_clone().unwrap())
        .stderr(slave.try_clone().unwrap())
        .spawn()
        .unwrap();

    let screen = Arc::new(Mutex::new(Vec::new()));
    let mut reader = master.try_clone().unwrap();
    let shown = Arc::clone(&screen);
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            shown.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    });

    assert!(
        wait_for(Duration::from_secs(10), || is_raw(&slave)),
        "attach never took the terminal"
    );
    // Ctrl-Space, then `[`: the default prefix and copy mode.
    master.write_all(b"\0[").unwrap();
    let in_copy_mode = wait_for(Duration::from_secs(10), || {
        String::from_utf8_lossy(&screen.lock().unwrap()).contains("Copy")
    });
    if !in_copy_mode {
        let _ = attach.kill();
        panic!("copy mode never opened");
    }

    rustix::process::kill_process(
        rustix::process::Pid::from_child(&attach),
        rustix::process::Signal::TERM,
    )
    .unwrap();
    let status = wait_exit(&mut attach, Duration::from_secs(5));
    assert!(status.success(), "expected a clean detach, got {status:?}");
    assert!(!is_raw(&slave), "the terminal was left in raw mode");
}
