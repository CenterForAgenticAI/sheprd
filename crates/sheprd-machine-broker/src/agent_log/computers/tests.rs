#![allow(clippy::unwrap_used)]

use super::*;
use std::{os::unix::fs::PermissionsExt as _, path::Path};
use tempfile::TempDir;

/// Stands in for `ssh`: notes its arguments, then does `body`.
fn fake_ssh(dir: &Path, body: &str) -> OsString {
    let path = dir.join("ssh");
    // Another test's fork may hold a script open for writing for a moment, so
    // a shell reads it instead of the kernel.
    let staged = dir.join("ssh.new");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}/calls'\n{body}\n",
        dir.display()
    );
    std::fs::write(&staged, script).unwrap();
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::rename(&staged, &path).unwrap();
    path.into()
}

fn computers(dir: &TempDir, body: &str) -> Computers {
    let listen = Box::new(|| {
        Ok(Listener {
            port: 7,
            _keep: Box::new(()),
        })
    });
    let ssh = fake_ssh(dir.path(), body);
    Computers::open(dir.path().join("computers.json"), ssh, listen)
}

fn wait_for(computers: &Computers, wanted: impl Fn(&LogLink) -> bool) -> LogComputer {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let list = computers.list();
        if let Some(found) = list.iter().find(|computer| wanted(&computer.link)) {
            return found.clone();
        }
        assert!(Instant::now() < deadline, "{list:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

const WORKS: &str = "echo Welcome; echo sheprd-log-ready; echo $$ > \"$0.pid\"; cat > /dev/null; echo > \"$0.ended\"";

#[test]
fn a_computer_connects_keeps_its_port_and_goes() {
    let dir = crate::test_dir::private_dir();
    let first = computers(&dir, WORKS);
    let added = first.add("me@db-01").unwrap();
    let connected = wait_for(&first, |link| *link == LogLink::Connected);
    assert_eq!(connected.port, added.port);
    let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
    let forward = format!("-R 127.0.0.1:{}:127.0.0.1:7 -- me@db-01", added.port);
    assert!(calls.contains(&forward), "{calls}");
    assert!(calls.contains("BatchMode=yes"));
    // Once more is the same computer.
    assert_eq!(first.add("me@db-01").unwrap().port, added.port);
    drop(first);

    let again = computers(&dir, WORKS);
    let back = wait_for(&again, |link| *link == LogLink::Connected);
    assert_eq!((back.host.as_str(), back.port), ("me@db-01", added.port));
    again.remove("me@db-01").unwrap();
    assert!(again.list().is_empty());
    assert!(again.remove("me@db-01").is_err());
    drop(again);
    assert!(computers(&dir, WORKS).list().is_empty());
}

#[test]
fn a_failure_says_what_to_do_and_a_retry_does_not_wait() {
    let dir = crate::test_dir::private_dir();
    let computers = computers(
        &dir,
        "echo 'me@db-01: Permission denied (publickey).' >&2; exit 255",
    );
    computers.add("db-01").unwrap();
    let failed = wait_for(&computers, |link| matches!(link, LogLink::Failed { .. }));
    let LogLink::Failed { reason } = failed.link else {
        unreachable!()
    };
    assert!(reason.contains("could not sign in to db-01"), "{reason}");
    // It would try again in ten minutes; asking makes it now.
    fake_ssh(dir.path(), WORKS);
    computers.add("db-01").unwrap();
    wait_for(&computers, |link| *link == LogLink::Connected);
}

#[test]
fn hosts_that_are_options_are_refused_wherever_they_come_from() {
    let dir = crate::test_dir::private_dir();
    let saved = r#"[
        {"host":"-oProxyCommand=x","port":20001,"id":"0123456789abcdef"},
        {"host":"command","port":20003,"id":"'; reboot; '0000"},
        {"host":"ok","port":20002,"id":"0123456789abcdef"}
    ]"#;
    std::fs::write(dir.path().join("computers.json"), saved).unwrap();
    let computers = computers(&dir, WORKS);
    assert!(computers.add("-oProxyCommand=x").is_err());
    let hosts: Vec<String> = computers.list().into_iter().map(|c| c.host).collect();
    assert_eq!(hosts, ["ok"]);
}

#[test]
fn only_its_own_last_connection_is_ended_to_free_the_port() {
    let port_taken = "echo 'Error: remote port forwarding failed for listen port' >&2; exit 255";
    let marker = |calls: &str| {
        let (_, rest) = calls.split_once("cat >/dev/null; :' ").unwrap();
        rest.lines().next().unwrap().to_owned()
    };
    let mut markers = Vec::new();
    for _ in 0..2 {
        let dir = crate::test_dir::private_dir();
        let computers = computers(&dir, port_taken);
        computers.add("db-01").unwrap();
        wait_for(&computers, |link| matches!(link, LogLink::Failed { .. }));
        drop(computers);
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        let marker = marker(&calls);
        let search = format!(
            "pgrep -u \"$(id -u)\" -f \"{}\\$\"",
            marker.replacen('s', "[s]", 1)
        );
        assert!(calls.contains(&search), "{calls}");
        markers.push(marker);
    }
    // The same account on the same computer, reached from two computers.
    assert_ne!(markers[0], markers[1]);
}

#[test]
fn failures_are_told_apart() {
    for (stderr, failure) in [
        (
            "Error: remote port forwarding failed for listen port 20001",
            Failure::PortTaken,
        ),
        ("Host key verification failed.", Failure::HostKey),
        (
            "me@h: Permission denied (publickey,password).",
            Failure::SignIn,
        ),
        (
            "ssh: Could not resolve hostname db-01\r\n\n",
            Failure::Other("ssh: Could not resolve hostname db-01".into()),
        ),
        ("", Failure::Other("The SSH connection ended".into())),
    ] {
        assert_eq!(Failure::of(stderr), failure, "{stderr}");
    }
}
