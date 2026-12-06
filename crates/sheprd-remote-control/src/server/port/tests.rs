use super::*;
use std::net::Ipv4Addr;

fn cmd(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

#[test]
fn only_this_users_daemon_for_another_state_is_a_stray() {
    let own = Path::new("/Users/me/.local/state/herdr/gpui/remote");
    // The m4max case: a test daemon on its own state, holding the port.
    let audit = cmd(&[
        "/Users/me/.local/bin/sheprd-remote-control",
        "serve",
        "--state-dir",
        "/tmp/sheprd-audit-state/herdr/gpui/remote",
        "--port",
        "7443",
    ]);
    assert_eq!(
        classify(&audit, true, own),
        (
            "sheprd-remote-control".into(),
            Kind::Stray("/tmp/sheprd-audit-state/herdr/gpui/remote".into())
        )
    );
    let older = cmd(&["herdr-remote-control", "serve", "--state-dir=/tmp/x"]);
    assert_eq!(classify(&older, true, own).1, Kind::Stray("/tmp/x".into()));
    // The daemon of this state, or one that names none, is never stopped.
    let same = cmd(&[
        "sheprd-remote-control",
        "serve",
        "--state-dir",
        own.to_str().unwrap(),
    ]);
    assert_eq!(classify(&same, true, own).1, Kind::Same);
    assert_eq!(
        classify(&cmd(&["sheprd-remote-control", "serve"]), true, own).1,
        Kind::Same
    );
    // Another user's, another command, or any other program is left alone.
    assert_eq!(classify(&audit, false, own).1, Kind::Other);
    let relay = cmd(&[
        "sheprd-remote-control",
        "relay-connect",
        "--state-dir",
        "/tmp/x",
    ]);
    assert_eq!(classify(&relay, true, own).1, Kind::Other);
    assert_eq!(
        classify(&cmd(&["/usr/sbin/httpd", "serve"]), true, own),
        ("httpd".into(), Kind::Other)
    );
    assert_eq!(classify(&[], true, own), (String::new(), Kind::Other));
}

#[test]
fn a_holder_is_named_with_why_it_holds_the_port() {
    let stray = Holder {
        pid: 74093,
        name: "herdr-remote-control".into(),
        kind: Kind::Stray("/tmp/audit".into()),
    };
    assert_eq!(
        stray.describe(),
        "PID 74093 (herdr-remote-control, a stray remote control daemon for /tmp/audit)"
    );
    let other = Holder {
        pid: 9,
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
    for _ in 0..200 {
        if held.lock().unwrap().is_some() {
            break;
        }
        tokio::time::advance(Duration::from_millis(50)).await;
        tokio::task::yield_now().await;
    }
    let named = held.lock().unwrap().clone().unwrap();
    assert!(!named.contains("stray"), "{named}");
    drop(holder);
    tokio::time::advance(RETRY).await;
    let taken = tokio::time::timeout(Duration::from_secs(60), waiting)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(taken.local_addr().unwrap().port(), port);
    assert!(held.lock().unwrap().is_none());
}
