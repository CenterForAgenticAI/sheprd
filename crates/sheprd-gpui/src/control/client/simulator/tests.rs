#![allow(clippy::unwrap_used)]
use super::{
    devices::{self, Device},
    package::{self, LOCKFILE, VERSION},
    server::{Host, Served},
};
use std::{
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    time::Duration,
};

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

/// Writes a program named `name`. By another process: a file this one had
/// open for writing could still be so in a child a parallel test starts, and
/// then not run.
fn program(dir: &Path, name: &str, script: &str) -> PathBuf {
    let path = dir.join(name);
    let written = sheprd_client::new_command("sh")
        .args(["-c", r#"printf '%s\n' "$2" > "$1" && chmod 700 "$1""#, "sh"])
        .arg(&path)
        .arg(format!("#!/bin/sh\n{script}"))
        .status()
        .unwrap();
    assert!(written.success());
    path
}

/// Installs an empty serve-sim, as `npm ci` in the current folder would.
const INSTALLS: &str = r#"echo "$@" >> "$(dirname "$0")/installs"
grep -q integrity package-lock.json || exit 1
mkdir -p node_modules/serve-sim/dist
: > node_modules/serve-sim/dist/serve-sim.js"#;

/// A host whose `node` is `script`.
fn host(dir: &Path, script: &str) -> Host {
    Host {
        xcrun: dir.join("xcrun"),
        npm: program(dir, "npm", INSTALLS),
        node: program(dir, "node", script),
        dir: dir.join("state"),
        start_limit: Duration::from_secs(20),
    }
}

/// Gives a server only `limit` to answer. Installs serve-sim first, with the
/// usual limit: on a busy computer that alone can take longer than `limit`.
fn answers_within(host: &mut Host, limit: Duration) {
    std::fs::create_dir_all(&host.dir).unwrap();
    package::install(&host.npm, &host.dir, host.start_limit).unwrap();
    host.start_limit = limit;
}

/// Shows `device` to a caller whose page always opens.
fn serve(host: &Host, device: &Device) -> crate::Result<(Served, bool)> {
    host.show(device, |_, _| Ok(()))
        .map(|(served, fresh, ())| (served, fresh))
}

/// Serves a page as serve-sim does, on the port it was given, to those with
/// the token. Not Python's own `http.server`, which looks up this computer's
/// name as it starts: that can take longer than a test may on a Mac.
const SERVES: &str = r#"echo "$@" >> "$(dirname "$0")/calls"
python3 -c '
import os, socket, sys
server = socket.create_server((sys.argv[1], int(sys.argv[2])))
token = os.environ["SERVE_SIM_AUTH_TOKEN"]
print("Viewer: http://localhost/#token=" + token, flush=True)
while True:
    client, _ = server.accept()
    asked = client.recv(4096)
    if asked:
        known = ("Authorization: Bearer " + token + "\r\n").encode() in asked
        status = b"200 OK" if known else b"401 Unauthorized"
        client.sendall(b"HTTP/1.1 " + status + b"\r\nContent-Length: 0\r\n\r\n")
    client.close()
' "$6" "$8""#;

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
fn a_failure_names_the_devices_opened_before_it() {
    use super::super::{ErrorCode, code};
    let io = || crate::Error::from(std::io::Error::other("no pipe"));
    let failed = || super::error(ErrorCode::Timeout, "Too slow");
    let (one, two) = (device(A, "One", "Booted"), device(B, "Two", "Booted"));
    assert_eq!(
        super::after([].into_iter(), failed()).to_string(),
        failed().to_string()
    );
    let error = super::after([&one, &two].into_iter(), failed());
    assert_eq!(code(&error), "timeout");
    let message = error.to_string();
    assert!(message.starts_with(&failed().to_string()), "{message}");
    assert!(
        message.ends_with(&format!("Already open: One ({A}), Two ({B})")),
        "{message}"
    );
    // One without a code keeps its type.
    let error = super::after([&one].into_iter(), io());
    assert_eq!(error.to_string(), io().to_string());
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
    let token = std::fs::read_to_string(host.dir.join("token")).unwrap();
    assert!(calls.lines().all(|call| call.contains("serve-sim.js")
        && call.contains("--host 127.0.0.1")
        && call.contains("--public-origin=http://127.0.0.1:")
        && call.starts_with("--require ")
        && !call.contains("--allow-exec")
        && !call.contains(&token)));
    // Nowhere another user could answer instead.
    assert_eq!(super::server::address(80), "http://127.0.0.1:80/");
    // One download for both.
    let installs = std::fs::read_to_string(dir.path().join("installs")).unwrap();
    assert_eq!(installs.lines().count(), 1);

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
    let refuse =
        |_: u16, _: &str| -> crate::Result<()> { Err(std::io::Error::other("no window").into()) };

    // While it opens, the lock keeps every other caller from sharing it.
    let held = host.show(&one, |port, token| {
        let lock = std::fs::File::open(host.dir.join(format!("{A}.lock")))?;
        assert!(lock.try_lock().is_err());
        refuse(port, token)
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

    // It prints its link, whose token is not for a message.
    let tells = r#"echo "http://localhost/#token=$SERVE_SIM_AUTH_TOKEN"; exit 1"#;
    host.node = program(dir.path(), "tells", tells);
    let error = serve(&host, &one).unwrap_err().to_string();
    assert!(error.contains("#token=…"), "{error}");

    host.node = dir.path().join("missing");
    let error = serve(&host, &one).unwrap_err().to_string();
    assert!(error.contains("Node.js"), "{error}");
}

#[test]
fn a_server_that_never_answers_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = host(dir.path(), "sleep 60");
    answers_within(&mut host, Duration::from_millis(300));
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

#[test]
fn serve_sim_is_installed_from_the_lockfile_and_nothing_partial_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let limit = Duration::from_secs(20);
    let broken = program(dir.path(), "broken", "echo 'EINTEGRITY sha512' >&2; exit 1");
    let error = package::install(&broken, &state, limit).unwrap_err();
    assert!(error.to_string().contains("EINTEGRITY"), "{error}");
    let slow = program(dir.path(), "slow", "sleep 60");
    let error = package::install(&slow, &state, Duration::from_millis(300)).unwrap_err();
    assert!(error.to_string().contains("too long"), "{error}");
    assert!(std::fs::read_dir(&state).unwrap().all(|entry| {
        entry.unwrap().path().extension().is_some() // The lock and the log.
    }));

    let npm = program(dir.path(), "npm", INSTALLS);
    let script = package::install(&npm, &state, limit).unwrap();
    assert!(script.is_file());
    // An install from another lockfile is replaced.
    let lockfile = state.join(format!("serve-sim-{VERSION}/package-lock.json"));
    std::fs::write(&lockfile, "{}").unwrap();
    package::install(&npm, &state, limit).unwrap();
    assert_eq!(std::fs::read_to_string(&lockfile).unwrap(), LOCKFILE);
    let installs = std::fs::read_to_string(dir.path().join("installs")).unwrap();
    assert_eq!(installs.lines().count(), 2);
    assert!(
        installs
            .lines()
            .all(|line| line.starts_with("ci --ignore-scripts"))
    );
}

#[test]
fn the_lockfile_pins_every_package_by_hash() {
    let lock: serde_json::Value = serde_json::from_str(LOCKFILE).unwrap();
    let packages = lock["packages"].as_object().unwrap();
    assert_eq!(packages["node_modules/serve-sim"]["version"], VERSION);
    assert_eq!(packages[""]["dependencies"]["serve-sim"], VERSION);
    for (name, package) in packages.iter().filter(|(name, _)| !name.is_empty()) {
        assert!(package["integrity"].is_string(), "{name}");
        let from = package["resolved"].as_str().unwrap();
        assert!(from.starts_with("https://registry.npmjs.org/"), "{name}");
    }
}

#[test]
fn one_private_token_signs_in_to_every_view() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), SERVES);
    let (a, b) = (device(A, "One", "Booted"), device(B, "Two", "Booted"));
    let token = |device| {
        host.show(device, |_, token| Ok(token.to_owned()))
            .unwrap()
            .2
    };
    let first = token(&a);
    assert_eq!(first.len(), 64);
    assert_eq!(first, token(&b));
    let file = std::fs::metadata(host.dir.join("token")).unwrap();
    assert_eq!(file.permissions().mode() & 0o777, 0o600);
    let folder = std::fs::metadata(&host.dir).unwrap();
    assert_eq!(folder.permissions().mode() & 0o777, 0o700);
    assert!(host.stop(A).unwrap() && host.stop(B).unwrap());
}

#[test]
fn the_token_lasts_as_long_as_some_view_runs() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), SERVES);
    let (a, b) = (device(A, "One", "Booted"), device(B, "Two", "Booted"));
    let token = |device| {
        host.show(device, |_, token| Ok(token.to_owned()))
            .unwrap()
            .2
    };
    let first = token(&a);
    assert_eq!(first, token(&b));
    // The other still runs with it.
    assert!(host.stop(A).unwrap());
    assert_eq!(first, token(&a));
    assert!(host.stop(A).unwrap() && host.stop(B).unwrap());
    assert!(!host.dir.join("token").exists());

    // One that is only starting keeps it too.
    let second = host.show(&a, |_, _| Ok(())).map(|_| ()).and_then(|()| {
        let starting = super::server::lock(&host.dir.join(format!("{B}.lock")))?;
        host.stop(A)?;
        assert!(host.dir.join("token").exists());
        drop(starting);
        Ok(std::fs::read_to_string(host.dir.join("token"))?)
    });
    // A server that ended by itself, as with its simulator, retires it when
    // the next one starts.
    let third = token(&a);
    assert_ne!(first, third);
    assert_ne!(second.unwrap(), third);
    assert!(host.stop(A).unwrap());
}

/// Needs a real Node, which CI's computers have; without one it says so.
#[test]
fn serve_sim_can_listen_on_its_own_port_only() {
    let dir = tempfile::tempdir().unwrap();
    let guard = dir.path().join("guard.cjs");
    std::fs::write(&guard, include_str!("one-port.cjs")).unwrap();
    let script = dir.path().join("listens.cjs");
    std::fs::write(
        &script,
        r#"const net = require("node:net"), http = require("node:http");
const own = Number(process.argv.at(-1));
const tries = [
  ["own", net, [own, "127.0.0.1"]],
  ["own options", http, [{ port: own, host: "127.0.0.1" }]],
  ["any", http, [0, "127.0.0.1"]],
  ["other", net, [{ port: own - 1, host: "127.0.0.1" }]],
  ["none", net, []],
];
(async () => {
  for (const [name, kind, args] of tries) {
    const server = kind.createServer();
    const result = await new Promise((done) => {
      server.once("error", (error) => done(error.code));
      server.once("listening", () => server.close(() => done("listens")));
      server.listen(...args);
    });
    console.log(name + ": " + result);
  }
})();"#,
    )
    .unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let output = match sheprd_client::new_command("node")
        .arg("--require")
        .args([&guard, &script])
        .args(["--port", &port.to_string()])
        .output()
    {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipped: no node");
            return;
        }
        Err(error) => panic!("{error}"),
    };
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "own: listens\nown options: listens\nany: EACCES\nother: EACCES\nnone: EACCES\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_server_anyone_could_use_is_never_shown() {
    let dir = tempfile::tempdir().unwrap();
    let open = SERVES.replace("401 Unauthorized", "200 OK");
    let mut host = host(dir.path(), &open);
    answers_within(&mut host, Duration::from_secs(2));
    let error = serve(&host, &device(A, "One", "Booted")).unwrap_err();
    assert!(error.to_string().contains("in time"), "{error}");
    assert!(host.served().unwrap().is_empty());
}
