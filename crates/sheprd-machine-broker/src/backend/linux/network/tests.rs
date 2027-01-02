#![allow(clippy::unwrap_used)]

use super::*;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    time::Duration,
};

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

fn policy(s: &str) -> Policy {
    Policy::parse(&words(s)).unwrap()
}

#[test]
fn exact_names_and_private_endpoints_only() {
    for bad in [
        "",
        "offline extra",
        "public extra",
        "private",
        "private 192.168.1.1:0",
        "private 169.254.169.254:80",
        "private 127.0.0.1:80",
        "private 1.1.1.1:80",
        "private 10.1.1.1:080",
        "private 10.2.0.0/16",
        "restricted",
        "restricted *.test.org",
        "restricted foo.",
        "restricted a..com",
        "restricted a-.com",
        "restricted a.local",
        "restricted http://pkg.org",
        "restricted 127.1",
        "restricted 0x7f.0x1",
        "restricted 1.1.1.1",
        "restricted [::ffff:127.0.0.1]",
    ] {
        assert!(Policy::parse(&words(bad)).is_none(), "{bad}");
    }
    assert!(Policy::parse(&words(&format!("restricted {}", "ok.org ".repeat(65)))).is_none());
    let restricted = policy("restricted PYPI.org");
    assert!(restricted.permits("pypi.org", 443, true));
    for name in [
        "pypi.org.evil.com",
        "evilpypi.org",
        "www.pypi.org",
        "1.1.1.1",
    ] {
        assert!(!restricted.permits(name, 443, true));
    }
    assert!(!restricted.permits("pypi.org", 80, true));
    assert!(!restricted.permits("pypi.org", 443, false));
    assert!(!Policy::default().permits("pypi.org", 443, true));
}

#[test]
fn deny_mixed_answers_host_lan_and_special_ranges() {
    let nets = [
        (Ipv4Addr::new(8, 8, 8, 1), Ipv4Addr::new(255, 255, 255, 0)),
        (Ipv4Addr::new(10, 0, 1, 5), Ipv4Addr::new(255, 255, 255, 0)),
    ];
    let good = Ipv4Addr::new(1, 1, 1, 1);
    let check = |ips: &[Ipv4Addr]| resolve::select(ips, 80, &Policy::Public, &nets);
    assert_eq!(check(&[good]).unwrap().ip(), &good);
    assert!(check(&[]).is_err());
    assert!(resolve::select(&[good], 80, &Policy::Public, &[]).is_err());
    for bad in [
        "0.1.2.3",
        "127.0.0.2",
        "10.0.0.1",
        "192.168.2.1",
        "172.31.1.4",
        "100.100.100.200",
        "169.254.169.254",
        "168.63.129.16",
        "8.8.8.1",
        "8.8.8.100",
        "192.0.0.10",
        "192.88.99.1",
        "198.18.1.1",
        "203.0.113.1",
        "224.1.2.3",
        "255.255.255.255",
    ] {
        let ip = bad.parse().unwrap();
        assert!(check(&[ip]).is_err(), "{bad}");
        assert!(check(&[good, ip]).is_err(), "{bad}");
    }
    let private = policy("private 10.0.1.4:8000 10.0.1.5:8000");
    assert!(private.permits_ip("10.0.1.4:8000".parse().unwrap(), &nets));
    for denied in [
        "10.0.1.4:80",
        "10.0.1.5:8000",
        "10.0.1.6:8000",
        "1.1.1.1:8000",
    ] {
        assert!(!private.permits_ip(denied.parse().unwrap(), &nets));
    }
    assert!(resolve::parse(b"::ffff:127.0.0.1 STREAM example.org\n").is_err());
    assert_eq!(
        resolve::parse(b"1.1.1.1 STREAM ok\n1.1.1.1 RAW\n").unwrap(),
        [good]
    );
}

#[test]
fn query_only_downloads_use_the_root_path_and_validate_the_authority() {
    let p = policy("restricted pypi.org");
    let req = proxy::parse(
        b"GET http://pypi.org?next=/a?b HTTP/1.1\r\nHost: pypi.org\r\n\r\n",
        &p,
    )
    .unwrap();
    assert_eq!(
        req.http.unwrap(),
        b"GET /?next=/a?b HTTP/1.1\r\nHost: pypi.org\r\nConnection: close\r\n\r\n"
    );
    assert!(proxy::parse(b"HEAD http://other.org?pypi.org HTTP/1.0\r\n\r\n", &p).is_none());
    assert!(
        proxy::parse(
            b"GET http://pypi.org?x HTTP/1.1\r\nHost: other.org\r\n\r\n",
            &p
        )
        .is_none()
    );
}

#[test]
fn rejects_ambiguous_proxy_requests_and_rebuilds_download() {
    let p = policy("restricted pypi.org");
    for headers in [
        "X: a\r\n".repeat(65),
        format!("X: {}\r\n", "a".repeat(16384)),
    ] {
        let request = format!("GET http://pypi.org/ HTTP/1.0\r\n{headers}\r\n");
        assert!(proxy::parse(request.as_bytes(), &p).is_none());
    }
    let req = proxy::parse(b"GET http://pypi.org/x?a=b HTTP/1.1\r\nHost: PYPI.org\r\nProxy-Authorization: secret\r\nRange: bytes=4-\r\n\r\n", &p).unwrap();
    assert_eq!(
        req.http.unwrap(),
        b"GET /x?a=b HTTP/1.1\r\nHost: pypi.org\r\nConnection: close\r\nRange: bytes=4-\r\n\r\n"
    );
    assert!(
        proxy::parse(b"CONNECT pypi.org:443 HTTP/1.0\r\n\r\n", &p)
            .unwrap()
            .http
            .is_none()
    );
    for bad in [
        "CONNECT pypi.org:443 HTTP/1.1\nHost: pypi.org:443\n\n",
        "CONNECT pypi.org:443 HTTP/1.1\r\nHost: other.org\r\n\r\n",
        "CONNECT pypi.org:443 HTTP/1.1\r\n\r\n",
        "CONNECT pypi.org:0443 HTTP/1.0\r\n\r\n",
        "GET http://pypi.org/ HTTP/1.1\r\nHost: pypi.org\r\nHost: pypi.org\r\n\r\n",
        "GET http://pypi.org/ HTTP/1.0\r\nContent-Length: 0\r\n\r\n",
        "GET http://pypi.org/ HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n",
        "GET http://pypi.org/ HTTP/1.0\r\n\r\nGET / HTTP/1.0\r\n\r\n",
        "POST http://pypi.org/ HTTP/1.0\r\n\r\n",
        "GET http://pypi.org@bad.org/ HTTP/1.0\r\n\r\n",
        "GET http://pypi.org//bad.org HTTP/1.0\r\n\r\n",
        "GET http://pypi.org\\@bad.org HTTP/1.0\r\n\r\n",
        "CONNECT [::ffff:1.1.1.1]:443 HTTP/1.0\r\n\r\n",
        "CONNECT 2130706433:443 HTTP/1.0\r\n\r\n",
        "CONNECT localhost:443 HTTP/1.0\r\n\r\n",
        "CONNECT 127.0.0.1:443 HTTP/1.0\r\n\r\n",
        "CONNECT pypi.org:80 HTTP/1.0\r\n\r\n",
    ] {
        assert!(
            proxy::parse(bad.as_bytes(), &Policy::Public).is_none(),
            "{bad:?}"
        );
    }
}

#[test]
fn restricted_tls_requires_one_matching_sni() {
    let mut hello = vec![1, 0, 0, 60, 3, 3];
    hello.extend([0; 32]);
    hello.extend([0, 0, 2, 0x13, 1, 1, 0, 0, 17, 0, 0, 0, 13, 0, 11, 0, 0, 8]);
    hello.extend(b"pypi.org");
    assert_eq!(tls::server_name(&hello), Some(b"pypi.org".as_slice()));
    for end in 0..hello.len() {
        assert_eq!(tls::server_name(&hello[..end]), None);
    }
    let record = [&[22, 3, 1, 0, 64][..], &hello].concat();
    let read = |host| {
        let mut bytes = record.as_slice();
        tls::hello(host, |out| bytes.read_exact(out))
    };
    assert_eq!(read("pypi.org").unwrap(), record);
    assert!(read("evil.org").is_err());
}

#[test]
fn grant_is_live_only_for_this_boot_and_revocation_closes_connections() {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let agent = dir.path().join("agent.sock");
    let _vm = UnixListener::bind(&agent).unwrap();
    let socket = dir.path().join("agent.sock_7471");
    let name = Name::try_from("test-net".to_owned()).unwrap();
    let change = |s| grant::request(&name, std::process::id(), &words(s)).unwrap();
    let network = Network::start(&name, &agent).unwrap();
    assert_eq!(change(""), Policy::Offline);
    assert!(!socket.exists());
    // Simulate a host crash. An inert socket must not become a grant or
    // prevent a subsequent explicit opt-in.
    drop(UnixListener::bind(&socket).unwrap());
    assert_eq!(change(""), Policy::Offline);
    assert_eq!(change("restricted pypi.org"), policy("restricted pypi.org"));
    assert!(grant::request(&name, std::process::id(), &words("public extra")).is_err());
    assert_eq!(change(""), policy("restricted pypi.org"));
    let mut denied = UnixStream::connect(&socket).unwrap();
    denied
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    denied
        .write_all(b"CONNECT bad.org:443 HTTP/1.0\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    denied.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 403"));
    let mut guest = UnixStream::connect(&socket).unwrap();
    guest
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    assert_eq!(change("offline"), Policy::Offline);
    assert!(!socket.exists());
    match guest.read(&mut [0]) {
        Ok(n) => assert_eq!(n, 0),
        Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset),
    }
    assert_eq!(change("public"), Policy::Public);
    drop(network);
    assert!(!socket.exists());
    let _restarted = restart(&name, &agent);
    assert_eq!(change(""), Policy::Offline);
}

/// Another test that starts a program holds a copy of every socket from its
/// fork to its exec, and the name of a closed one stays taken meanwhile.
fn restart(name: &Name, agent: &Path) -> Network {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match Network::start(name, agent) {
            Err(error) if error.kind() == ErrorKind::AddrInUse && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            started => return started.unwrap(),
        }
    }
}

#[test]
fn proxy_refuses_shared_directories_and_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let agent = dir.path().join("agent.sock");
    let _vm = UnixListener::bind(&agent).unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Proxy::bind(&agent, Policy::Public).is_err());
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.path().join("agent.sock_7471");
    fs::write(&path, b"keep").unwrap();
    assert!(Proxy::bind(&agent, Policy::Public).is_err());
    assert_eq!(fs::read(path).unwrap(), b"keep");
}

fn run_tunnel(check: impl FnOnce(&mut UnixStream, &mut TcpStream)) -> io::Result<()> {
    let (mut client, mut guest) = UnixStream::pair().unwrap();
    let (stop, cancel) = UnixStream::pair().unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut upstream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut server, _) = listener.accept().unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let worker = thread::spawn(move || {
        proxy::relay(
            &mut guest,
            &mut upstream,
            true,
            &cancel,
            Instant::now() + Duration::from_secs(3),
        )
    });
    check(&mut client, &mut server);
    drop(stop);
    worker.join().unwrap()
}

#[test]
fn tunnel_moves_bytes_both_ways_and_obeys_cancellation() {
    let result = run_tunnel(|client, server| {
        let mut buf = [0; 3];
        client.write_all(b"req").unwrap();
        server.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"req");
        server.write_all(b"res").unwrap();
        client.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"res");
    });
    assert_eq!(result.unwrap_err().kind(), ErrorKind::Interrupted);
}

#[test]
fn tunnel_delivers_replies_after_a_write_half_close() {
    run_tunnel(|client, server| {
        client.write_all(b"req").unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let mut bytes = Vec::new();
        server.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"req");
        server.write_all(b"response").unwrap();
        server.shutdown(Shutdown::Write).unwrap();
        bytes.clear();
        client.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"response");
    })
    .unwrap();
}

#[test]
fn tunnel_accepts_uploads_after_the_server_finishes_writing() {
    run_tunnel(|client, server| {
        server.shutdown(Shutdown::Write).unwrap();
        assert_eq!(client.read(&mut [0]).unwrap(), 0);
        client.write_all(b"upload").unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let mut bytes = Vec::new();
        server.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"upload");
    })
    .unwrap();
}
