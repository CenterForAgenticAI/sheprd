use super::*;
use std::net::Ipv4Addr;

fn cmd(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn abs(path: &str) -> String {
    if cfg!(windows) {
        format!("C:{path}")
    } else {
        path.to_owned()
    }
}

#[test]
fn only_this_users_daemon_for_another_state_is_a_stray() {
    let own_text = abs("/Users/me/.local/state/herdr/gpui/remote");
    let own = Path::new(&own_text);
    let audit_state = abs("/tmp/sheprd-audit-state/herdr/gpui/remote");
    let other_state = abs("/tmp/x");
    // The m4max case: a test daemon on its own state, holding the port.
    let audit = cmd(&[
        "/Users/me/.local/bin/sheprd-remote-control",
        "serve",
        "--state-dir",
        &audit_state,
        "--port",
        "7443",
    ]);
    assert_eq!(
        classify(&audit, None, true, own),
        (
            "sheprd-remote-control".into(),
            Kind::Stray(PathBuf::from(&audit_state))
        )
    );
    let older_flag = format!("--state-dir={other_state}");
    let older = cmd(&["herdr-remote-control", "serve", &older_flag]);
    assert_eq!(
        classify(&older, None, true, own).1,
        Kind::Stray(PathBuf::from(&other_state))
    );
    // The daemon of this state, or one that names none, is never stopped.
    let same = cmd(&["sheprd-remote-control", "serve", "--state-dir", &own_text]);
    assert_eq!(classify(&same, None, true, own).1, Kind::Same);
    assert_eq!(
        classify(&cmd(&["sheprd-remote-control", "serve"]), None, true, own).1,
        Kind::Same
    );
    // Another user's, another command, or any other program is left alone.
    assert_eq!(classify(&audit, None, false, own).1, Kind::Other);
    let relay = cmd(&[
        "sheprd-remote-control",
        "relay-connect",
        "--state-dir",
        &other_state,
    ]);
    assert_eq!(classify(&relay, None, true, own).1, Kind::Other);
    assert_eq!(
        classify(&cmd(&["/usr/sbin/httpd", "serve"]), None, true, own),
        ("httpd".into(), Kind::Other)
    );
    assert_eq!(classify(&[], None, true, own), (String::new(), Kind::Other));
}

#[test]
fn relative_state_dir_resolves_against_the_holders_cwd_never_ours() {
    let root = tempfile::tempdir().unwrap();
    let dir_a = root.path().join("a");
    let dir_b = root.path().join("b");
    let state_a = dir_a.join("data");
    let state_b = dir_b.join("data");
    std::fs::create_dir_all(&state_a).unwrap();
    std::fs::create_dir_all(&state_b).unwrap();

    let relative = cmd(&["sheprd-remote-control", "serve", "--state-dir", "data"]);
    // Holder started in `a` with `--state-dir data`, while we serve `b/data`:
    // resolved against `a`, this is a stray daemon, not `Same`.
    assert_eq!(
        classify(&relative, Some(&dir_a), true, &state_b),
        ("sheprd-remote-control".into(), Kind::Stray(state_a))
    );
    // Holder started in `b` with `--state-dir data`, while we serve `b/data`:
    // resolved against `b`, this is the same daemon.
    assert_eq!(
        classify(&relative, Some(&dir_b), true, &state_b).1,
        Kind::Same
    );
    // Without the holder's cwd, a relative `--state-dir` is left as `Other`
    // even if it would match our own working directory.
    let our_cwd = std::env::current_dir().unwrap();
    let relative_dot = cmd(&["sheprd-remote-control", "serve", "--state-dir", "."]);
    assert_eq!(classify(&relative_dot, None, true, &our_cwd).1, Kind::Other);
    assert_eq!(
        classify(&relative, Some(Path::new("relative/cwd")), true, &state_b).1,
        Kind::Other
    );
}

#[test]
fn reused_pid_or_changed_process_is_not_signaled() {
    let own_text = abs("/Users/me/.local/state/herdr/gpui/remote");
    let own = Path::new(&own_text);
    let audit_state = abs("/tmp/audit");
    let stray_cmd = cmd(&[
        "/Users/me/.local/bin/sheprd-remote-control",
        "serve",
        "--state-dir",
        &audit_state,
    ]);
    let holder = Holder {
        pid: 74093,
        start_time: Some(1_700_000_123),
        name: "sheprd-remote-control".into(),
        kind: Kind::Stray(PathBuf::from(&audit_state)),
    };
    assert!(still_same_stray(
        &holder,
        1_700_000_123,
        &stray_cmd,
        None,
        true,
        own
    ));
    // Reused PID with a newer start time is rejected even if the command matches.
    assert!(!still_same_stray(
        &holder,
        1_700_000_999,
        &stray_cmd,
        None,
        true,
        own
    ));
    // Unknown start time (`0` or `None`) is never signaled.
    assert!(!still_same_stray(&holder, 0, &stray_cmd, None, true, own));
    let no_start = Holder {
        start_time: None,
        ..holder.clone()
    };
    assert!(!still_same_stray(
        &no_start,
        1_700_000_123,
        &stray_cmd,
        None,
        true,
        own
    ));
    // Reused PID running another program, another user, or another state is rejected.
    let editor = cmd(&["/usr/bin/vim", "notes.md"]);
    assert!(!still_same_stray(
        &holder,
        1_700_000_123,
        &editor,
        None,
        true,
        own
    ));
    assert!(!still_same_stray(
        &holder,
        1_700_000_123,
        &stray_cmd,
        None,
        false,
        own
    ));
    let same_cmd = cmd(&[
        "/Users/me/.local/bin/sheprd-remote-control",
        "serve",
        "--state-dir",
        &own_text,
    ]);
    assert!(!still_same_stray(
        &holder,
        1_700_000_123,
        &same_cmd,
        None,
        true,
        own
    ));
    // A `Same` or `Other` holder is never stopped.
    let same_holder = Holder {
        kind: Kind::Same,
        ..holder
    };
    assert!(!still_same_stray(
        &same_holder,
        1_700_000_123,
        &stray_cmd,
        None,
        true,
        own
    ));
}

#[test]
fn a_holder_is_named_with_why_it_holds_the_port() {
    let stray = Holder {
        pid: 74093,
        start_time: Some(1_700_000_000),
        name: "herdr-remote-control".into(),
        kind: Kind::Stray("/tmp/audit".into()),
    };
    assert_eq!(
        stray.describe(),
        "PID 74093 (herdr-remote-control, a stray remote control daemon for /tmp/audit)"
    );
    let other = Holder {
        pid: 9,
        start_time: None,
        name: "nginx".into(),
        kind: Kind::Other,
    };
    assert_eq!(other.describe(), "PID 9 (nginx)");
}

#[tokio::test]
async fn the_port_is_taken_once_its_holder_lets_go() {
    let holder = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = holder.local_addr().unwrap().port();
    let held = Held::default();
    let state = tempfile::tempdir().unwrap();
    tokio::time::pause();
    let waiting = tokio::spawn(wait(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        port,
        state.path().to_owned(),
        held.clone(),
    ));
    // This test holds it, which is no stray: named, not stopped.
    // `holder()` runs on a blocking OS thread, so wait on wall-clock time
    // while Tokio's clock is paused instead of advancing virtual time in a
    // tight loop that can outrun `/proc` inspection under load.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let named = loop {
        if let Some(named) = held.lock().unwrap().clone() {
            break named;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "port::wait did not record the holder within 10s"
        );
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(!named.contains("stray"), "{named}");
    drop(holder);
    tokio::task::yield_now().await;
    tokio::time::advance(RETRY).await;
    let taken = tokio::time::timeout(Duration::from_secs(60), waiting)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(taken.local_addr().unwrap().port(), port);
    assert!(held.lock().unwrap().is_none());
}
