#![allow(clippy::unwrap_used)]
use super::{
    devices::{self, Device},
    server::{Host, PACKAGE, Served},
};
use std::{path::Path, time::Duration};

const A: &str = "AAAAAAAA-0000-4000-8000-000000000001";
const B: &str = "BBBBBBBB-0000-4000-8000-000000000002";
const C: &str = "CCCCCCCC-0000-4000-8000-000000000003";

fn device(udid: &str, name: &str, state: &str) -> Device {
    Device {
        udid: udid.into(),
        name: name.into(),
        state: state.into(),
        runtime: "iOS 27.2".into(),
    }
}

/// A host whose `npx` is `script`.
fn host(dir: &Path, script: &str) -> Host {
    let npx = dir.join("npx");
    // Written by another process: a file this one had open for writing could
    // still be so in a child a parallel test starts, and then not run.
    let written = sheprd_client::new_command("sh")
        .args(["-c", r#"printf '%s\n' "$2" > "$1" && chmod 700 "$1""#, "sh"])
        .arg(&npx)
        .arg(format!("#!/bin/sh\n{script}"))
        .status()
        .unwrap();
    assert!(written.success());
    Host {
        xcrun: dir.join("xcrun"),
        npx,
        dir: dir.join("state"),
        start_limit: Duration::from_secs(20),
    }
}

/// Shows `device` to a caller whose page always opens.
fn serve(host: &Host, device: &Device) -> crate::Result<(Served, bool)> {
    host.show(device, |_| Ok(()))
        .map(|(served, fresh, ())| (served, fresh))
}

/// Serves a page as serve-sim does, on the port it was given. Not Python's
/// own `http.server`, which looks up this computer's name as it starts: that
/// can take longer than a test may on a Mac.
const SERVES: &str = r#"echo "$@" >> "$(dirname "$0")/calls"
python3 -c '
import socket, sys
server = socket.create_server((sys.argv[1], int(sys.argv[2])))
while True:
    client, _ = server.accept()
    if client.recv(4096):
        client.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
    client.close()
' "$5" "$7""#;

#[test]
fn listing_keeps_ios_devices_and_puts_running_ones_first() {
    let json = format!(
        r#"{{"devices":{{
        "com.apple.CoreSimulator.SimRuntime.iOS-27-2":[
          {{"udid":"{A}","name":"iPhone 17","state":"Shutdown"}},
          {{"udid":"{B}","name":"iPad","state":"Booted"}},
          {{"udid":"../../etc","name":"Bad","state":"Booted"}}],
        "com.apple.CoreSimulator.SimRuntime.watchOS-27-0":[
          {{"udid":"{C}","name":"Watch","state":"Booted"}}]}}}}"#
    );
    assert_eq!(
        devices::parse(json.as_bytes()).unwrap(),
        [
            device(B, "iPad", "Booted"),
            device(A, "iPhone 17", "Shutdown")
        ]
    );
}

#[test]
fn a_device_is_never_guessed_among_several() {
    let mut known = vec![
        device(A, "iPhone 17", "Shutdown"),
        device(B, "iPhone 17", "Booted"),
        device(C, "iPad", "Shutdown"),
    ];
    // The running one of two with a name, and the only running one.
    assert_eq!(
        devices::choose(&known, &["iPhone 17".into()]).unwrap()[0].udid,
        B
    );
    assert_eq!(devices::choose(&known, &[]).unwrap()[0].udid, B);
    // A name and an id of one device show it once.
    let both = ["iPad".into(), C.to_lowercase()];
    assert_eq!(devices::choose(&known, &both).unwrap().len(), 1);
    known[2].state = "Booted".into();
    assert!(devices::choose(&known, &[]).is_err());
    known[0].state = "Booted".into();
    assert!(devices::choose(&known, &["iPhone 17".into()]).is_err());
    assert!(devices::choose(&known, &["Pixel".into()]).is_err());
}

#[test]
fn two_simulators_are_served_reused_and_stopped_apart() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), SERVES);
    let (a, b) = (device(A, "One", "Booted"), device(B, "Two", "Booted"));

    let (first, fresh) = serve(&host, &a).unwrap();
    assert!(fresh);
    let (second, _) = serve(&host, &b).unwrap();
    assert_ne!(first.port, second.port);
    assert_eq!(serve(&host, &a).unwrap(), (first.clone(), false));
    assert_eq!(host.served().unwrap(), [A, B]);

    let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
    assert_eq!(calls.lines().count(), 2);
    assert!(calls.lines().all(|call| call.contains(PACKAGE)
        && call.contains("--host 127.0.0.1")
        && !call.contains("--allow-exec")));

    assert!(host.stop(A).unwrap());
    assert_eq!(host.running(A).unwrap(), None);
    assert!(std::net::TcpStream::connect(("127.0.0.1", first.port)).is_err());
    assert_eq!(host.running(B).unwrap(), Some(second));
    assert!(!host.stop(A).unwrap());
    assert!(host.stop(B).unwrap());
    assert!(host.served().unwrap().is_empty());
}

#[test]
fn a_page_nobody_can_show_ends_only_the_server_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), SERVES);
    let one = device(A, "One", "Booted");
    let refuse = |_| -> crate::Result<()> { Err(std::io::Error::other("no window").into()) };

    // While it opens, the lock keeps every other caller from sharing it.
    let held = host.show(&one, |_| {
        let lock = std::fs::File::open(host.dir.join(format!("{A}.lock")))?;
        assert!(lock.try_lock().is_err());
        refuse(0)
    });
    assert!(held.is_err());
    assert_eq!(host.running(A).unwrap(), None);

    let (served, _) = serve(&host, &one).unwrap();
    assert!(host.show(&one, refuse).is_err());
    assert_eq!(host.running(A).unwrap(), Some(served));
    assert!(host.stop(A).unwrap());
}

#[test]
fn a_failed_start_says_why_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = host(dir.path(), "echo 'No framebuffer ports' >&2; exit 1");
    let one = device(A, "One", "Booted");
    let error = serve(&host, &one).unwrap_err().to_string();
    assert!(error.contains("No framebuffer ports"), "{error}");
    assert!(host.served().unwrap().is_empty());

    host.npx = dir.path().join("missing");
    let error = serve(&host, &one).unwrap_err().to_string();
    assert!(error.contains("Node.js"), "{error}");
}

#[test]
fn a_server_that_never_answers_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = host(dir.path(), "sleep 60");
    host.start_limit = Duration::from_millis(300);
    let error = serve(&host, &device(A, "One", "Booted")).unwrap_err();
    assert!(error.to_string().contains("in time"), "{error}");
    assert!(host.served().unwrap().is_empty());
}

#[test]
fn a_reused_process_id_is_never_signalled() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), "exit 1");
    let mut other = sheprd_client::new_command("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    std::fs::create_dir(&host.dir).unwrap();
    std::fs::write(
        host.dir.join(format!("{A}.json")),
        format!(r#"{{"pid":{},"port":1}}"#, other.id()),
    )
    .unwrap();
    assert!(!host.stop(A).unwrap());
    assert!(other.try_wait().unwrap().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
}
