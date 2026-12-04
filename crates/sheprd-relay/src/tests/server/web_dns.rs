//! The web zone's DNS: what it answers, and what it refuses.

use super::signing_key;
use crate::{
    Limits, RouteId,
    hub::{Access, Hub},
    web_share::{
        AcmeValue, HostLabel, Zone,
        dns::{Authority, CAA_ISSUER, serve_tcp, serve_udp},
    },
};
use std::{net::IpAddr, sync::Arc, time::Duration};

const ZONE: &str = "fra1.sheprd-relay.dev";

fn authority() -> Authority {
    let zone = Zone::parse(ZONE).unwrap();
    let hub = Hub::new(Limits::default(), Access::Open).with_web_zone(Some(zone.clone()));
    Authority {
        hub: Arc::new(hub),
        zone,
        addresses: vec!["203.0.113.5".parse().unwrap()],
    }
}

fn query(name: &str, kind: u16) -> Vec<u8> {
    let mut bytes = vec![0xab, 0xcd, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in name.split('.') {
        bytes.push(u8::try_from(label.len()).unwrap());
        bytes.extend_from_slice(label.as_bytes());
    }
    bytes.push(0);
    bytes.extend_from_slice(&kind.to_be_bytes());
    bytes.extend_from_slice(&1u16.to_be_bytes());
    bytes
}

/// What a response says: its code, whether it is authoritative, and the
/// type and data of each answer and authority record.
#[derive(Debug)]
struct Response {
    code: u8,
    authoritative: bool,
    answers: Vec<(u16, Vec<u8>)>,
    authority: Vec<u16>,
}

fn parse(query: &[u8], bytes: &[u8]) -> Response {
    assert_eq!(&bytes[..2], &query[..2], "the id is echoed");
    assert!(bytes[2] & 0x80 != 0, "a response");
    let count = |at: usize| usize::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]));
    let (answers, authority) = (count(6), count(8));
    // The question comes back as it was asked.
    let question_end = query.len();
    assert_eq!(&bytes[12..question_end], &query[12..]);
    let mut at = question_end;
    let mut records = Vec::new();
    for _ in 0..answers + authority {
        // A pointer, or a name written out.
        if bytes[at] & 0xc0 == 0xc0 {
            at += 2;
        } else {
            while bytes[at] != 0 {
                at += usize::from(bytes[at]) + 1;
            }
            at += 1;
        }
        let kind = u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let length = usize::from(u16::from_be_bytes([bytes[at + 8], bytes[at + 9]]));
        records.push((kind, bytes[at + 10..at + 10 + length].to_vec()));
        at += 10 + length;
    }
    assert_eq!(at, bytes.len());
    Response {
        code: bytes[3] & 0x0f,
        authoritative: bytes[2] & 0x04 != 0,
        authority: records[answers..].iter().map(|(kind, _)| *kind).collect(),
        answers: records[..answers].to_vec(),
    }
}

fn ask(authority: &Authority, name: &str, kind: u16) -> Response {
    let query = query(name, kind);
    parse(&query, &authority.answer(&query).unwrap())
}

fn host() -> HostLabel {
    HostLabel::of(&RouteId::of(signing_key(1).verifying_key()))
}

#[test]
fn every_share_name_of_a_host_resolves_to_the_relay() {
    let authority = authority();
    // Whatever its case: resolvers randomize it (0x20).
    let name = format!(
        "K7q2.{}.FRA1.sheprd-relay.dev",
        host().as_str().to_ascii_uppercase()
    );
    let response = ask(&authority, &name, 1);
    assert_eq!(response.code, 0);
    assert!(response.authoritative);
    assert_eq!(response.answers, vec![(1, vec![203, 0, 113, 5])]);
    // No IPv6 address: no data, and the SOA for how long to remember that.
    let response = ask(&authority, &name, 28);
    assert_eq!((response.code, response.answers.len()), (0, 0));
    assert_eq!(response.authority, vec![6]);
    assert_eq!(
        ask(&authority, &format!("ns.{ZONE}"), 1).answers,
        vec![(1, vec![203, 0, 113, 5])]
    );
}

#[test]
fn the_challenge_is_served_only_while_its_listener_set_it() {
    let authority = authority();
    let name = format!("_acme-challenge.{}.{ZONE}", host());
    assert!(ask(&authority, &name, 16).answers.is_empty());
    let route = RouteId::of(signing_key(1).verifying_key());
    let listener = authority
        .hub
        .register(route, "198.51.100.1".parse::<IpAddr>().unwrap())
        .unwrap();
    listener.set_web(true);
    let value = AcmeValue::parse(&"x".repeat(43)).unwrap();
    listener.set_acme(Some(value));
    let mut expected = vec![43];
    expected.extend_from_slice(value.as_bytes());
    assert_eq!(ask(&authority, &name, 16).answers, vec![(16, expected)]);
    drop(listener);
    assert!(ask(&authority, &name, 16).answers.is_empty());
}

#[test]
fn the_zone_names_its_server_and_lets_only_dns_01_issue() {
    let authority = authority();
    let caa = ask(&authority, ZONE, 257);
    let mut expected = vec![0, 5];
    expected.extend_from_slice(b"issue");
    expected.extend_from_slice(CAA_ISSUER.as_bytes());
    assert_eq!(caa.answers, vec![(257, expected)]);
    let ns = ask(&authority, ZONE, 2);
    assert_eq!(ns.answers.len(), 1);
    assert_eq!(ask(&authority, ZONE, 6).answers[0].0, 6);
    // A host exists, with nothing of its own, so a CA looking for CAA
    // there climbs to the zone.
    let at_host = ask(&authority, &format!("{}.{ZONE}", host()), 257);
    assert_eq!((at_host.code, at_host.answers.len()), (0, 0));
}

#[test]
fn other_names_are_nxdomain_and_other_zones_refused() {
    let authority = authority();
    for name in [
        format!("a.b.{}.{ZONE}", host()),
        format!("nothost.{ZONE}"),
        format!("a.nothost.{ZONE}"),
    ] {
        let response = ask(&authority, &name, 1);
        assert_eq!(response.code, 3, "{name}");
        assert_eq!(response.authority, vec![6]);
    }
    let response = ask(&authority, "example.org", 1);
    assert_eq!(response.code, 5);
    assert!(!response.authoritative);
}

#[test]
fn responses_other_opcodes_and_garbage_are_handled() {
    let authority = authority();
    let mut response = query(ZONE, 1);
    response[2] |= 0x80;
    assert!(authority.answer(&response).is_none());
    let mut notify = query(ZONE, 6);
    notify[2] = 0x20;
    assert_eq!(authority.answer(&notify).unwrap()[3] & 0x0f, 4);
    assert!(authority.answer(&[0; 5]).is_none());
    let mut pointer = query(ZONE, 1);
    pointer[12] = 0xc0;
    assert_eq!(authority.answer(&pointer).unwrap()[3] & 0x0f, 1);
    let good = query(&format!("a.{}.{ZONE}", host()), 16);
    for cut in 0..good.len() {
        let _ = authority.answer(&good[..cut]);
    }
    for index in 0..good.len() {
        let mut mangled = good.clone();
        mangled[index] ^= 0xff;
        let _ = authority.answer(&mangled);
    }
}

#[tokio::test]
async fn it_answers_over_udp() {
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    tokio::spawn(serve_udp(socket, Arc::new(authority())));
    let client = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let query = query(&format!("a.{}.{ZONE}", host()), 1);
    client.send_to(&query, address).await.unwrap();
    let mut buffer = [0; 512];
    let (count, _) = tokio::time::timeout(Duration::from_secs(5), client.recv_from(&mut buffer))
        .await
        .unwrap()
        .unwrap();
    let response = parse(&query, &buffer[..count]);
    assert_eq!(response.answers, vec![(1, vec![203, 0, 113, 5])]);
}

#[tokio::test]
async fn over_the_limit_udp_is_sent_to_tcp_not_dropped() {
    // A forged source must not silence the address it names, so past the
    // rate every answer is the question alone with TC set.
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    tokio::spawn(serve_udp(socket, Arc::new(authority())));
    let client = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let query = query(&format!("a.{}.{ZONE}", host()), 1);
    let mut truncated = 0;
    let mut buffer = [0; 512];
    for _ in 0..3_000 {
        client.send_to(&query, address).await.unwrap();
        let (count, _) =
            tokio::time::timeout(Duration::from_secs(5), client.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
        if buffer[2] & 0x02 != 0 {
            assert_eq!(&buffer[12..count], &query[12..]);
            assert_eq!(&buffer[6..12], &[0; 6]);
            assert_eq!(count, query.len());
            truncated += 1;
        }
    }
    assert!(truncated > 0, "the rate never ran out");
}

#[tokio::test]
async fn a_udp_flood_does_not_close_the_tcp_retry() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let authority = Arc::new(authority());
    let udp = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_address = udp.local_addr().unwrap();
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tcp_address = tcp.local_addr().unwrap();
    tokio::spawn(serve_udp(udp, Arc::clone(&authority)));
    tokio::spawn(serve_tcp(tcp, Arc::clone(&authority)));
    // Spend this address's UDP allowance until answers come back cut.
    let client = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let query = query(&format!("a.{}.{ZONE}", host()), 1);
    let mut buffer = [0; 512];
    loop {
        client.send_to(&query, udp_address).await.unwrap();
        let read = tokio::time::timeout(Duration::from_secs(5), client.recv_from(&mut buffer));
        read.await.unwrap().unwrap();
        if buffer[2] & 0x02 != 0 {
            break;
        }
    }
    // The retry over TCP is answered in full.
    let mut stream = tokio::net::TcpStream::connect(tcp_address).await.unwrap();
    let framed = [
        &u16::try_from(query.len()).unwrap().to_be_bytes()[..],
        &query,
    ]
    .concat();
    stream.write_all(&framed).await.unwrap();
    let mut length = [0; 2];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut length))
        .await
        .unwrap()
        .unwrap();
    let mut answer = vec![0; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut answer).await.unwrap();
    assert_eq!(
        parse(&query, &answer).answers,
        vec![(1, vec![203, 0, 113, 5])]
    );
}

#[tokio::test]
async fn a_tcp_client_that_stops_reading_times_out_and_frees_its_slot() {
    use tokio::io::AsyncWriteExt;

    let zone = Zone::parse(ZONE).unwrap();
    let limits = Limits {
        max_connections_per_ip: 1,
        ..Limits::default()
    };
    let hub = Arc::new(Hub::new(limits, Access::Open).with_web_zone(Some(zone.clone())));
    let authority = Arc::new(Authority {
        hub: Arc::clone(&hub),
        zone,
        addresses: vec!["203.0.113.5".parse().unwrap()],
    });
    let peer: std::net::SocketAddr = "198.51.100.7:54321".parse().unwrap();
    let (mut client, server) = tokio::io::duplex(64);
    let task = tokio::spawn({
        let authority = Arc::clone(&authority);
        async move {
            authority
                .connection_with_idle(server, peer, Duration::from_millis(50))
                .await;
        }
    });

    // Send queries without reading replies so the server's reply buffer
    // fills and `write_all` blocks until its idle timeout fires.
    let raw = query(&format!("a.{}.{ZONE}", host()), 1);
    let framed = [&u16::try_from(raw.len()).unwrap().to_be_bytes()[..], &raw].concat();
    for _ in 0..4 {
        if client.write_all(&framed).await.is_err() {
            break;
        }
    }

    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("a stalled TCP DNS reply must time out")
        .unwrap();
    assert!(
        hub.admit(peer.ip(), crate::metrics::Kind::Web).is_ok(),
        "the timed-out TCP DNS task must release its connection slot"
    );
}
