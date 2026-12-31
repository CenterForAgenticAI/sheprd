use super::*;
use sheprd_machine_broker_client::protocol::LeaseId;
use std::os::unix::{
    fs::{PermissionsExt as _, symlink},
    net::UnixListener,
};

fn options(args: &str) -> Option<Preview> {
    parse(
        &args
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    )
}

#[test]
fn only_numeric_ports_and_one_named_sandbox() {
    let selected = options("box 8000 --socket /broker --local-port 9090 --json").unwrap();
    assert_eq!(selected.opts.socket.as_deref(), Some(Path::new("/broker")));
    assert_eq!((selected.guest, selected.local), (8000, 9090));
    assert_eq!(options("box 1").unwrap().local, 0);
    for bad in [
        "box",
        "../box 80",
        "box 0",
        "box 65536",
        "box +80",
        "box 10.0.0.1:80",
        "box 80 --local-port 0.0.0.0:80",
        "box 80 --local-port 65536",
        "box 80 --local-port 1 --local-port 2",
        "box 80 --bind 0.0.0.0",
        "box 80 --socket",
        "box 80 --json --json",
        "box 80 other",
    ] {
        assert!(options(bad).is_none(), "{bad}");
    }
    let mut json = Vec::new();
    selected.announce(&mut json, 9090).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&json).unwrap(),
        serde_json::json!({
            "machine": "box", "guest_port": 8000, "local_port": 9090, "url": "http://127.0.0.1:9090/"
        })
    );
}

#[test]
fn only_an_active_driver_for_this_sandbox_and_owner_can_forward() {
    let lease = LeaseInfo {
        network: Default::default(),
        lease_id: LeaseId::new("preview"),
        machine: "box".into(),
        owner: person().unwrap(),
        role: LeaseRole::Driver,
        disposable: false,
        source_image: None,
        expires_in_seconds: 10,
        paused_for_human: None,
    };
    assert!(active(&lease, &lease));
    let mut other = lease.clone();
    other.owner.id = "other".into();
    for lost in [
        other,
        LeaseInfo {
            lease_id: LeaseId::new("another"),
            ..lease.clone()
        },
        LeaseInfo {
            machine: "other".into(),
            ..lease.clone()
        },
        LeaseInfo {
            role: LeaseRole::Watcher,
            ..lease.clone()
        },
        LeaseInfo {
            paused_for_human: Some("pause".into()),
            ..lease.clone()
        },
        LeaseInfo {
            expires_in_seconds: 0,
            ..lease.clone()
        },
    ] {
        assert!(!active(&lease, &lost));
    }
}

fn guest_socket() -> (tempfile::TempDir, Guest, UnixListener) {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let guest = Guest {
        socket: dir.path().join("agent.sock"),
        cookie: [b'a'; 32],
        port: 70000,
    };
    let listener = UnixListener::bind(&guest.socket).unwrap();
    (dir, guest, listener)
}

#[test]
fn no_links_public_runtime_or_unverified_guest() {
    let (dir, guest, listener) = guest_socket();
    private_socket(&guest.socket).unwrap();
    let alias = dir.path().join("alias");
    symlink(&guest.socket, &alias).unwrap();
    assert_eq!(
        private_socket(&alias).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(private_socket(&guest.socket).is_err());
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    for answer in [
        "no\n",
        "OK 12345678901234567890\n",
        "OK 7\nwrong cookie",
        "OK 7\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    ] {
        let worker = thread::spawn({
            let guest = guest.clone();
            move || guest.open()
        });
        let mut socket = accept(&listener);
        socket.write_all(answer.as_bytes()).unwrap();
        socket.shutdown(Shutdown::Write).unwrap();
        assert!(worker.join().unwrap().is_err());
    }
}

fn accept(listener: &UnixListener) -> UnixStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + CONNECT;
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(err) if err.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(2));
            }
            Err(err) => panic!("missing vsock connection: {err}"),
        }
    };
    socket.set_read_timeout(Some(CONNECT)).unwrap();
    socket.set_write_timeout(Some(CONNECT)).unwrap();
    // Like Firecracker, parse only the first read.
    let mut request = [0; 32];
    let count = socket.read(&mut request).unwrap();
    assert_eq!(&request[..count], b"CONNECT 70000\n");
    socket
}

#[test]
fn revoked_lease_closes_live_browser_guest_control_and_listener() {
    let (_dir, guest, listener) = guest_socket();
    let local = listen(0).unwrap();
    let address = local.local_addr().unwrap();
    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
    let revoked = Arc::new(AtomicBool::new(false));
    let lost = revoked.clone();
    let (control, mut helper) = UnixStream::pair().unwrap();
    helper.set_read_timeout(Some(CONNECT)).unwrap();
    let worker = thread::spawn(move || {
        serve(local, guest, control, &AtomicBool::new(false), || {
            if lost.load(Ordering::Acquire) {
                Err(Error::Lost)
            } else {
                Ok(())
            }
        })
    });

    let mut browser = TcpStream::connect(address).unwrap();
    browser.set_read_timeout(Some(CONNECT)).unwrap();
    browser.set_write_timeout(Some(CONNECT)).unwrap();
    let mut app = accept(&listener);
    app.write_all(b"OK 123\naaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        .unwrap();
    let mut marker = [0];
    app.read_exact(&mut marker).unwrap();
    assert_eq!(marker, *b"+");
    let request = b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
    browser.write_all(request).unwrap();
    let mut received = vec![0; request.len()];
    app.read_exact(&mut received).unwrap();
    assert_eq!(received, request);
    let body = vec![0xfe; CHUNK * 3 + 7];
    app.write_all(&body).unwrap();
    received.resize(body.len(), 0);
    browser.read_exact(&mut received).unwrap();
    assert_eq!(received, body);
    revoked.store(true, Ordering::Release);
    assert!(matches!(worker.join().unwrap(), Err(Error::Lost)));
    assert_eq!(browser.read(&mut marker).unwrap(), 0);
    assert_eq!(app.read(&mut marker).unwrap(), 0);
    assert_eq!(helper.read(&mut marker).unwrap(), 0);
    assert!(TcpStream::connect(address).is_err());
}

#[test]
fn short_writes_finish_the_buffer_before_reading_more() {
    let mut pipe = Pipe::new();
    let bytes = vec![7; CHUNK * 2];
    let mut source = bytes.as_slice();
    let mut first = [0; 3];
    let mut rest = vec![0; CHUNK - first.len()];
    assert!(
        pipe.pump(
            &mut source,
            &mut first.as_mut_slice(),
            |_, _| unreachable!()
        )
        .unwrap()
    );
    assert_eq!(source.len(), CHUNK);
    assert!(
        pipe.pump(&mut source, &mut rest.as_mut_slice(), |_, _| unreachable!())
            .unwrap()
    );
    assert_eq!(source.len(), CHUNK);
    assert_eq!(first, [7; 3]);
    assert_eq!(rest, bytes[first.len()..CHUNK]);
}

#[test]
fn browser_can_finish_writing_then_read_a_response() {
    let listener = listen(0).unwrap();
    let mut browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (host, mut app) = UnixStream::pair().unwrap();
    let mut stream = Stream::new(listener.accept().unwrap().0, host).unwrap();
    browser.set_read_timeout(Some(CONNECT)).unwrap();
    app.set_read_timeout(Some(CONNECT)).unwrap();
    browser.write_all(b"request").unwrap();
    browser.shutdown(Shutdown::Write).unwrap();
    let deadline = Instant::now() + CONNECT;
    while !stream.upload.closed {
        assert!(Instant::now() < deadline);
        assert!(stream.pump(&mut false).unwrap());
    }
    let mut received = Vec::new();
    app.read_to_end(&mut received).unwrap();
    assert_eq!(received, b"+request");
    app.write_all(b"response").unwrap();
    app.shutdown(Shutdown::Write).unwrap();
    while stream.pump(&mut false).unwrap() {
        assert!(Instant::now() < deadline);
    }
    received.clear();
    browser.read_to_end(&mut received).unwrap();
    assert_eq!(received, b"response");
}

#[test]
fn guest_helper_accepts_only_the_host_and_dials_only_guest_loopback() {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../linux/sheprd-machine-agent/forward.py");
    // A socket pair stands in for AF_VSOCK, which needs a real guest.
    let result = sheprd_client::new_command("python3")
        .args([
            "-I",
            "-B",
            "-c",
            r#"
import runpy, socket, sys, threading
helper = runpy.run_path(sys.argv[1])
class Listener:
    def accept(self):
        return wrong, (3, 1234)
wrong, peer = socket.socketpair()
assert helper["accept_host"](Listener()) is None
assert peer.recv(1) == b""
server = socket.socket()
server.bind(("127.0.0.1", 0))
server.listen()
server.settimeout(2)
host, guest = socket.socketpair()
host.settimeout(2)
slots = threading.BoundedSemaphore(1)
slots.acquire()
thread = threading.Thread(target=helper["forward"], daemon=True,
    args=(guest, server.getsockname()[1], b"cookie", slots))
thread.start()
assert host.recv(6) == b"cookie"
host.sendall(b"+abc")
host.shutdown(socket.SHUT_WR)
app, addr = server.accept()
app.settimeout(2)
assert addr[0] == "127.0.0.1"
assert app.makefile("rb").read() == b"abc"
app.sendall(b"xyz")
app.shutdown(socket.SHUT_WR)
assert host.makefile("rb").read() == b"xyz"
thread.join(2)
assert not thread.is_alive() and slots.acquire(blocking=False)

# Losing the controller ends the helper even with no browser connections.
class ControlListener:
    def settimeout(self, t):
        pass
    def accept(self):
        return control, (2, 99)
    def fileno(self):
        return server.fileno()
client, control = socket.socketpair()
client.settimeout(2)
thread = threading.Thread(target=helper["serve"], daemon=True,
    args=(ControlListener(), 8000, b"cookie"))
thread.start()
assert client.recv(6) == b"cookie"
client.sendall(b".")
assert client.recv(1) == b"."
client.close()
thread.join(2)
assert not thread.is_alive() and control.fileno() == -1
"#,
        ])
        .arg(script)
        .status()
        .unwrap();
    assert!(result.success());
}
