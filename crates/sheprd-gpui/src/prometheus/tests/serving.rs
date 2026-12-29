use super::super::{
    server::{Reply, Server, reply},
    tally::Tally,
};
use std::{
    io::{Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    num::NonZeroU16,
    sync::Arc,
    time::{Duration, Instant},
};

/// A port nothing listens on; one just let go of.
pub(super) fn free_port() -> NonZeroU16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    NonZeroU16::new(listener.local_addr().unwrap().port()).unwrap()
}

fn connect(port: NonZeroU16) -> TcpStream {
    let due = Instant::now() + Duration::from_secs(10);
    loop {
        match TcpStream::connect((Ipv4Addr::LOCALHOST, port.get())) {
            Ok(stream) => return stream,
            Err(error) => assert!(Instant::now() < due, "{error}"),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn ask(port: NonZeroU16, request: &str) -> String {
    try_ask(port, request).unwrap()
}

fn try_ask(port: NonZeroU16, request: &str) -> std::io::Result<String> {
    let mut stream = connect(port);
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(request.as_bytes())?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    Ok(answer)
}

pub(super) const SCRAPE: &str = "GET /metrics HTTP/1.1\r\nHost: localhost:9464\r\n\r\n";

#[test]
fn a_scrape_reads_what_was_last_published() {
    let port = free_port();
    let server = Server::start(port).unwrap();
    server.publish(Arc::new(Tally {
        windows: 3,
        ..Tally::default()
    }));
    let answer = ask(port, SCRAPE);
    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    assert!(
        answer.contains("Content-Type: text/plain; version=0.0.4"),
        "{answer}"
    );
    assert!(answer.contains("\nsheprd_windows 3\n"), "{answer}");
    assert!(
        answer.contains("\nprocess_resident_memory_bytes "),
        "{answer}"
    );
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    assert!(
        head.contains(&format!("Content-Length: {}\r\n", body.len())),
        "{head}"
    );
    assert!(ask(port, SCRAPE).contains("\nsheprd_scrapes_total 2\n"));
}

#[test]
fn dropping_the_server_frees_its_port() {
    let port = free_port();
    let server = Server::start(port).unwrap();
    ask(port, SCRAPE);
    drop(server);
    let due = Instant::now() + Duration::from_secs(10);
    while TcpListener::bind((Ipv4Addr::LOCALHOST, port.get())).is_err() {
        assert!(Instant::now() < due, "still open");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_taken_port_is_asked_for_again() {
    let port = free_port();
    let held = TcpListener::bind((Ipv4Addr::LOCALHOST, port.get())).unwrap();
    let _server = Server::start(port).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    drop(held);
    // Until the server asks again the port is anyone's: a test beside this
    // one may be given it, or a process being started still hold it open,
    // and either ends the connection. A scraper asks again, and so does this.
    let due = Instant::now() + Duration::from_secs(10);
    loop {
        match try_ask(port, SCRAPE) {
            Ok(answer) if answer.starts_with("HTTP/1.1 200 OK") => break,
            other => assert!(Instant::now() < due, "{other:?}"),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_endless_request_is_cut_off() {
    let port = free_port();
    let _server = Server::start(port).unwrap();
    let mut stream = connect(port);
    // The server may close before all of it is written.
    let _ = stream.write_all(&[b'a'; 9 * 1024]);
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    assert!(!String::from_utf8_lossy(&answer).contains("200 OK"));
    assert!(ask(port, SCRAPE).starts_with("HTTP/1.1 200 OK"));
}

#[test]
fn only_this_computer_asking_for_metrics_is_answered() {
    let ask = |line: &str, host: &str| reply(&format!("{line}\r\nAccept: */*\r\nHost: {host}"));
    for host in [
        "127.0.0.1:9464",
        "localhost",
        "LOCALHOST:1",
        "[::1]:9464",
        "[::1]",
    ] {
        assert_eq!(ask("GET /metrics HTTP/1.1", host), Reply::Metrics, "{host}");
    }
    assert_eq!(
        ask("GET /metrics?a=b HTTP/1.1", "localhost"),
        Reply::Metrics
    );
    for host in [
        "example.org",
        "example.org:9464",
        "127.0.0.1.example.org",
        "",
        "localhost.evil",
    ] {
        assert_eq!(
            ask("GET /metrics HTTP/1.1", host),
            Reply::Refused("403 Forbidden"),
            "{host}"
        );
    }
    let refused = [
        ("GET / HTTP/1.1", "404 Not Found"),
        ("GET /metricsx HTTP/1.1", "404 Not Found"),
        ("POST /metrics HTTP/1.1", "405 Method Not Allowed"),
        ("GET /metrics", "400 Bad Request"),
        ("GET /metrics HTTP/1.1 more", "400 Bad Request"),
    ];
    for (line, status) in refused {
        assert_eq!(ask(line, "localhost"), Reply::Refused(status), "{line}");
    }
    assert_eq!(
        reply("GET /metrics HTTP/1.1"),
        Reply::Refused("400 Bad Request")
    );
    assert_eq!(
        reply("GET /metrics HTTP/1.1\r\nHost: localhost\r\nHost: example.org"),
        Reply::Refused("400 Bad Request")
    );
}
