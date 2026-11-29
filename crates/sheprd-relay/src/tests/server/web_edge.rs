//! The web share port end to end: a browser's TLS bytes reach the
//! listener whose share it names, untouched, and anything else goes to
//! the fallback with the caller's address, or is turned away.

use super::{connect, listen_only, next, next_control, options, send_json, signing_key, start};
use crate::{
    Limits, Options, RouteId,
    socket::{FromListener, ToPeer},
    tests::web_share::rustls_hello,
    web_share::{
        HostLabel, Zone,
        edge::{Edge, proxy_header, run},
    },
    wire::Status,
};
use futures_util::SinkExt;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_tungstenite::tungstenite::Message as Frame;

const ZONE: &str = "fra1.sheprd-relay.dev";

struct Fixture {
    http: SocketAddr,
    edge: SocketAddr,
    fallback: TcpListener,
}

async fn fixture() -> Fixture {
    fixture_with(Limits::default()).await
}

async fn fixture_with(limits: Limits) -> Fixture {
    let zone = Zone::parse(ZONE).unwrap();
    let options = Options {
        web_zone: Some(zone.clone()),
        ..options(limits)
    };
    let (http, hub) = start(&options).await;
    let fallback = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let edge = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = edge.local_addr().unwrap();
    let state = Edge {
        hub,
        zone,
        fallback: Some(fallback.local_addr().unwrap().to_string().into()),
    };
    tokio::spawn(run(edge, Arc::new(state)));
    Fixture {
        http,
        edge: address,
        fallback,
    }
}

fn share_name(route: &str) -> String {
    let host = HostLabel::of(&RouteId::parse(route).unwrap());
    Zone::parse(ZONE).unwrap().share_name("k7q2m9xw", &host)
}

/// Reads exactly `count` bytes within five seconds.
async fn read_exactly(stream: &mut TcpStream, count: usize) -> Vec<u8> {
    let mut bytes = vec![0; count];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut bytes))
        .await
        .unwrap()
        .unwrap();
    bytes
}

#[tokio::test]
async fn a_browser_reaches_the_listener_whose_share_it_names() {
    let fixture = fixture().await;
    let (mut listener, route) = listen_only(fixture.http, &signing_key(1), None).await;
    send_json(&mut listener, &FromListener::Web { id: None, on: true }).await;
    let ToPeer::Status { status, .. } = next_control(&mut listener).await else {
        panic!("expected a status");
    };
    assert_eq!(status, Status::Ok);

    let hello = rustls_hello(&share_name(&route));
    let mut browser = TcpStream::connect(fixture.edge).await.unwrap();
    browser.write_all(&hello).await.unwrap();
    let ToPeer::IncomingWeb { session, visitor } = next_control(&mut listener).await else {
        panic!("expected a web visitor");
    };
    assert_eq!(
        visitor.parse::<SocketAddr>().unwrap(),
        browser.local_addr().unwrap()
    );
    let mut accepted = connect(fixture.http, &format!("/v1/accept/{session}"))
        .await
        .unwrap();
    // The listener gets the ClientHello as the browser sent it.
    let mut received = Vec::new();
    while received.len() < hello.len() {
        match next(&mut accepted).await {
            Some(Frame::Binary(bytes)) => received.extend_from_slice(&bytes),
            other => panic!("expected bytes, got {other:?}"),
        }
    }
    assert_eq!(received, hello);
    // And what it answers reaches the browser.
    accepted
        .send(Frame::Binary(b"server hello".to_vec().into()))
        .await
        .unwrap();
    assert_eq!(read_exactly(&mut browser, 12).await, b"server hello");
}

#[tokio::test]
async fn a_share_whose_listener_takes_no_browsers_is_an_unknown_name() {
    let fixture = fixture().await;
    let (_listener, route) = listen_only(fixture.http, &signing_key(2), None).await;
    let mut browser = TcpStream::connect(fixture.edge).await.unwrap();
    browser
        .write_all(&rustls_hello(&share_name(&route)))
        .await
        .unwrap();
    // A fatal unrecognized_name alert, then the end.
    assert_eq!(
        read_exactly(&mut browser, 7).await,
        [0x15, 0x03, 0x03, 0x00, 0x02, 0x02, 0x70]
    );
}

#[tokio::test]
async fn other_names_go_to_the_fallback_with_the_callers_address() {
    let fixture = fixture().await;
    let hello = rustls_hello("relay.example.org");
    let mut browser = TcpStream::connect(fixture.edge).await.unwrap();
    browser.write_all(&hello).await.unwrap();
    let (mut upstream, _) = tokio::time::timeout(Duration::from_secs(5), fixture.fallback.accept())
        .await
        .unwrap()
        .unwrap();
    let header = proxy_header(browser.local_addr().unwrap(), fixture.edge);
    let mut expected = header.clone();
    expected.extend_from_slice(&hello);
    assert_eq!(read_exactly(&mut upstream, expected.len()).await, expected);
    upstream.write_all(b"from caddy").await.unwrap();
    assert_eq!(read_exactly(&mut browser, 10).await, b"from caddy");
}

#[tokio::test]
async fn bytes_that_are_not_tls_are_closed() {
    let fixture = fixture().await;
    let mut browser = TcpStream::connect(fixture.edge).await.unwrap();
    browser
        .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), browser.read_to_end(&mut rest));
    assert_eq!(read.await.unwrap().unwrap(), 0);
}

#[test]
fn proxy_headers_follow_version_2() {
    let v4 = proxy_header(
        "203.0.113.7:51000".parse().unwrap(),
        "198.51.100.1:443".parse().unwrap(),
    );
    assert_eq!(&v4[..12], b"\r\n\r\n\0\r\nQUIT\n");
    assert_eq!(&v4[12..16], &[0x21, 0x11, 0, 12]);
    assert_eq!(&v4[16..20], &[203, 0, 113, 7]);
    assert_eq!(&v4[24..], &[0xc7, 0x38, 0x01, 0xbb]);
    let mixed = proxy_header(
        "[2001:db8::7]:51000".parse().unwrap(),
        "198.51.100.1:443".parse().unwrap(),
    );
    assert_eq!(&mixed[12..16], &[0x21, 0x21, 0, 36]);
    assert_eq!(mixed.len(), 16 + 36);
}

#[tokio::test]
async fn what_was_read_before_the_session_respects_the_frame_limit() {
    let fixture = fixture_with(Limits {
        max_frame: 1024,
        ..Limits::default()
    })
    .await;
    let (mut listener, route) = listen_only(fixture.http, &signing_key(3), None).await;
    send_json(&mut listener, &FromListener::Web { id: None, on: true }).await;
    next_control(&mut listener).await;
    // A ClientHello and early bytes well past one frame, sent at once, so
    // the relay reads them all before the session starts.
    let mut sent = rustls_hello(&share_name(&route));
    sent.extend(std::iter::repeat_n(0x17, 3000));
    let mut browser = TcpStream::connect(fixture.edge).await.unwrap();
    browser.write_all(&sent).await.unwrap();
    let ToPeer::IncomingWeb { session, .. } = next_control(&mut listener).await else {
        panic!("expected a web visitor");
    };
    let mut accepted = connect(fixture.http, &format!("/v1/accept/{session}"))
        .await
        .unwrap();
    let mut received = Vec::new();
    while received.len() < sent.len() {
        match next(&mut accepted).await {
            Some(Frame::Binary(bytes)) => {
                assert!(bytes.len() <= 1024, "a frame of {} bytes", bytes.len());
                received.extend_from_slice(&bytes);
            }
            other => panic!("expected bytes, got {other:?}"),
        }
    }
    assert_eq!(received, sent);
}
