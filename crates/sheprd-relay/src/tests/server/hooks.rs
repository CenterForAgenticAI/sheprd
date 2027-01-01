//! Webhooks at the relay's own name: off unless turned on, handed only to a
//! computer that named the address, and refused without a ban.

use super::*;
use crate::{
    hooks::{Answer, Delivery, read_delivery, write_answer},
    hub::{Accepted, Registration},
    route::hooks_dial_key,
    splice::Peer,
};
use axum::{body::Body, extract::connect_info::MockConnectInfo, http::Request};
use http_body_util::BodyExt;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tower::ServiceExt;

const SECRET: [u8; 32] = [7; 32];

fn relay(on: bool) -> (axum::Router, Arc<Hub>) {
    let options = Options {
        webhooks: on,
        public_host: Some("relay.example".into()),
        ..Options::default()
    };
    let (app, hub) = app(&options, None).unwrap();
    (
        app.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443)))),
        hub,
    )
}

fn address(route: &RouteId) -> String {
    format!(
        "/hooks/{route}/{}/h/{}",
        URL_SAFE_NO_PAD.encode(SECRET),
        "k".repeat(43)
    )
}

fn post(path: &str, content_type: &str, body: Vec<u8>) -> Request<Body> {
    Request::post(path)
        .header("content-type", content_type)
        .header("content-length", body.len())
        .header("x-github-event", "ping")
        .header("cookie", "a=b")
        .header("x-forwarded-for", "203.0.113.9")
        .body(Body::from(body))
        .unwrap()
}

async fn send(app: &axum::Router, request: Request<Body>) -> u16 {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert!(status >= 400 || body.is_empty());
    status
}

/// A computer listening on `route` that named its webhooks address.
fn listening(hub: &Arc<Hub>, route: RouteId) -> Registration {
    let listener = hub.register(route, "127.0.0.2".parse().unwrap()).unwrap();
    listener.set_dial_keys(&[public(&hooks_dial_key(&SECRET))]);
    listener
}

/// Accepts the next delivery and reads it whole.
async fn accept(hub: &Arc<Hub>, listener: &mut Registration) -> (DuplexStream, Delivery, Vec<u8>) {
    let incoming = listener.incoming.recv().await.unwrap();
    let accepted = hub.accept(incoming.session).unwrap();
    let (mut computer, relay_end) = tokio::io::duplex(64);
    let sent = accepted.send(Accepted {
        peer: Peer::Pipe(relay_end),
        permit: None,
        window: None,
    });
    assert!(sent.is_ok());
    let mut bytes = Vec::new();
    for _ in 0..2 {
        let length = computer.read_u32().await.unwrap();
        bytes.extend_from_slice(&length.to_be_bytes());
        let start = bytes.len();
        bytes.resize(start + length as usize, 0);
        computer.read_exact(&mut bytes[start..]).await.unwrap();
    }
    let (delivery, body) = read_delivery(&mut bytes.as_slice()).unwrap();
    (computer, delivery, body)
}

async fn reply(mut computer: DuplexStream, status: u16) {
    let mut bytes = Vec::new();
    write_answer(&mut bytes, Answer { status }).unwrap();
    computer.write_all(&bytes).await.unwrap();
    computer.shutdown().await.unwrap();
}

#[tokio::test]
async fn webhooks_are_off_unless_turned_on() {
    let route = RouteId::from_bytes([1; 32]);
    for on in [false, true] {
        let (app, _hub) = relay(on);
        let request = Request::get("/v1/info").body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let info: crate::endpoint::Info = serde_json::from_slice(&body).unwrap();
        assert_eq!(info.webhooks, on);
        // A computer that is off, or never was: the sender may try again.
        let request = post(&address(&route), "application/json", b"{}".to_vec());
        assert_eq!(send(&app, request).await, if on { 503 } else { 404 });
    }
}

#[tokio::test]
async fn a_webhook_reaches_the_computer_that_named_its_address() {
    let (app, hub) = relay(true);
    let route = RouteId::from_bytes([1; 32]);
    let mut listener = listening(&hub, route);
    let body = vec![b'x'; 300 * 1024];
    let sent = tokio::spawn({
        let request = post(
            &format!("{}?source=test", address(&route)),
            "application/json",
            body.clone(),
        );
        let app = app.clone();
        async move { send(&app, request).await }
    });
    let (computer, delivery, read) = accept(&hub, &mut listener).await;
    assert_eq!(delivery.token, "k".repeat(43));
    assert_eq!(delivery.query.as_deref(), Some("source=test"));
    assert!(delivery.sender.is_some());
    let has = |name: &str| delivery.headers.iter().any(|(key, _)| key == name);
    assert!(has("x-github-event") && has("content-type"));
    assert!(!has("cookie") && !has("x-forwarded-for"));
    assert_eq!(read, body);
    reply(computer, 202).await;
    assert_eq!(sent.await.unwrap(), 202);

    // A computer that answers what no webhook gets, or nothing, is a bad
    // gateway, which Sheprd asks GitHub about again.
    for status in [Some(302), None] {
        let sent = tokio::spawn({
            let request = post(&address(&route), "application/json", b"{}".to_vec());
            let app = app.clone();
            async move { send(&app, request).await }
        });
        let (computer, _, _) = accept(&hub, &mut listener).await;
        match status {
            Some(status) => reply(computer, status).await,
            None => drop(computer),
        }
        assert_eq!(sent.await.unwrap(), 502);
    }
}

#[tokio::test]
async fn only_well_formed_webhooks_are_handed_over_and_none_earns_a_ban() {
    let (app, hub) = relay(true);
    let route = RouteId::from_bytes([1; 32]);
    let mut listener = listening(&hub, route);
    let path = address(&route);
    let json = "application/json";
    let other = path.replace(&URL_SAFE_NO_PAD.encode(SECRET), &"A".repeat(43));
    let mut unsized_body = post(&path, json, b"{}".to_vec());
    unsized_body.headers_mut().remove("content-length");
    let mut heavy = post(&path, json, b"{}".to_vec());
    heavy
        .headers_mut()
        .insert("x-heavy", "h".repeat(17 * 1024).parse().unwrap());
    for (request, expected) in [
        (post(&other, json, b"{}".to_vec()), 503),
        (post(&format!("{path}x"), json, b"{}".to_vec()), 404),
        (post("/hooks/nope/nope/h/nope", json, b"{}".to_vec()), 404),
        (post(&path, "text/html", b"{}".to_vec()), 415),
        (post(&path, json, vec![b'x'; 1024 * 1024 + 1]), 413),
        (unsized_body, 411),
        (heavy, 431),
        (Request::get(&path).body(Body::empty()).unwrap(), 405),
    ] {
        assert_eq!(send(&app, request).await, expected);
    }
    // This computer's own allowance is spent; another's is not. Any one request
    // may still pass, as the allowance refills every 100 ms.
    let mut limited = false;
    for _ in 0..700 {
        limited |= send(&app, post(&path, "text/html", Vec::new())).await == 429;
    }
    assert!(limited);
    let second = RouteId::from_bytes([2; 32]);
    let _second = listening(&hub, second);
    let request = post(&address(&second), "text/html", Vec::new());
    assert_eq!(send(&app, request).await, 415);
    assert!(!hub.is_banned("127.0.0.1".parse().unwrap()));
    assert!(listener.incoming.try_recv().is_err());
}

#[tokio::test]
async fn an_oversized_webhook_is_read_whole_so_a_proxy_passes_its_refusal_on() {
    let options = Options {
        webhooks: true,
        public_host: Some("relay.example".into()),
        ..Options::default()
    };
    let (app, hub) = app(&options, None).unwrap();
    let route = RouteId::from_bytes([1; 32]);
    let _listener = listening(&hub, route);
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address_here = tcp.local_addr().unwrap();
    tokio::spawn(async move {
        let service = app.into_make_service_with_connect_info::<SocketAddr>();
        axum::serve(tcp, service).await.unwrap();
    });
    let body = vec![b'x'; 8 * 1024 * 1024];
    let mut sender = TcpStream::connect(address_here).await.unwrap();
    let head = format!(
        "POST {} HTTP/1.1\r\nhost: relay.example\r\ncontent-type: application/json\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n",
        address(&route),
        body.len()
    );
    sender.write_all(head.as_bytes()).await.unwrap();
    sender.write_all(&body).await.unwrap();
    let mut answer = Vec::new();
    sender.read_to_end(&mut answer).await.unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 413 "));
}

/// Waits until `hub` has `wanted` sessions open.
async fn sessions(hub: &Hub, wanted: usize) {
    for _ in 0..400 {
        if hub.sessions().len() == wanted {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{} sessions, not {wanted}", hub.sessions().len());
}

#[tokio::test]
async fn a_computer_that_stops_reading_gets_its_turns_back() {
    let (app, hub) = relay(true);
    let route = RouteId::from_bytes([1; 32]);
    let mut listener = listening(&hub, route);
    let mut stalled = Vec::new();
    for _ in 0..4 {
        let app = app.clone();
        let request = post(&address(&route), "application/json", vec![b'x'; 300 * 1024]);
        let sent = tokio::spawn(async move { send(&app, request).await });
        let incoming = listener.incoming.recv().await.unwrap();
        let accepted = hub.accept(incoming.session).unwrap();
        let (computer, relay_end) = tokio::io::duplex(64);
        let peer = Peer::Pipe(relay_end);
        assert!(
            accepted
                .send(Accepted {
                    peer,
                    permit: None,
                    window: None
                })
                .is_ok()
        );
        stalled.push((sent, computer));
    }
    sessions(&hub, 4).await;
    // The computer never reads: each sender gives up, as the deadline would.
    for (sent, _) in &stalled {
        sent.abort();
    }
    sessions(&hub, 0).await;
    let request = post(&address(&route), "application/json", b"{}".to_vec());
    let sent = tokio::spawn(async move { send(&app, request).await });
    let (computer, ..) = accept(&hub, &mut listener).await;
    reply(computer, 202).await;
    assert_eq!(sent.await.unwrap(), 202);
}

#[tokio::test]
async fn made_up_addresses_are_held_back_and_one_that_worked_is_not() {
    let (app, hub) = relay(true);
    let route = RouteId::from_bytes([1; 32]);
    let _listener = listening(&hub, route);
    let path = address(&route);
    let html = || post(&path, "text/html", Vec::new());
    assert_eq!(send(&app, html()).await, 415);
    let mut made_up = Vec::new();
    for seed in 0..200_u8 {
        let secret = URL_SAFE_NO_PAD.encode([seed; 32]);
        let other = path.replace(&URL_SAFE_NO_PAD.encode(SECRET), &secret);
        if seed != SECRET[0] {
            made_up.push(send(&app, post(&other, "text/html", Vec::new())).await);
        }
    }
    assert_eq!(made_up[0], 503);
    // Not always the last: a try is given back every 100 ms.
    assert!(made_up.contains(&429));
    assert_eq!(send(&app, html()).await, 415);
    assert!(!hub.is_banned("127.0.0.1".parse().unwrap()));
}

#[tokio::test]
async fn a_computer_sent_too_much_is_sent_no_more_but_not_charged_for_it() {
    let options = Options {
        webhooks: true,
        public_host: Some("relay.example".into()),
        limits: Limits {
            max_transfer_per_hour: 100 * 1024,
            ..Limits::default()
        },
        ..Options::default()
    };
    let (app, hub) = app(&options, None).unwrap();
    let app = app.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
    let computer = "203.0.113.90".parse().unwrap();
    let listen = |seed: u8, address| {
        let route = RouteId::from_bytes([seed; 32]);
        let listener = hub.register(route, address).unwrap();
        listener.set_dial_keys(&[public(&hooks_dial_key(&SECRET))]);
        (route, listener)
    };
    let (route, mut listener) = listen(1, computer);
    let (second, _second) = listen(2, computer);
    let (other, _other) = listen(3, "198.51.100.90".parse().unwrap());
    let json = "application/json";
    // Past what bans an address that sent it.
    let request = post(&address(&route), json, vec![b'x'; 500 * 1024]);
    let sent = tokio::spawn({
        let app = app.clone();
        async move { send(&app, request).await }
    });
    let (end, ..) = accept(&hub, &mut listener).await;
    reply(end, 202).await;
    assert_eq!(sent.await.unwrap(), 202);
    sessions(&hub, 0).await;
    assert!(!hub.over_budget(computer));
    assert!(!hub.is_banned(computer));
    // No more this hour, nor on another route of the same address.
    for route in [route, second] {
        let request = post(&address(&route), json, b"{}".to_vec());
        assert_eq!(send(&app, request).await, 429);
    }
    let request = post(&address(&other), "text/html", Vec::new());
    assert_eq!(send(&app, request).await, 415);
}

#[tokio::test]
async fn forwarded_webhooks_count_deliveries_hosts_and_repositories_without_leaking_names() {
    let (app, hub) = relay(true);
    let first = RouteId::from_bytes([11; 32]);
    let second = RouteId::from_bytes([12; 32]);
    let mut first_listener = listening(&hub, first);
    let mut second_listener = listening(&hub, second);

    let deliver = |app: axum::Router,
                   path: String,
                   content_type: &'static str,
                   body: Vec<u8>,
                   reply_status: u16| async move {
        let request = post(&path, content_type, body);
        let status = send(&app, request).await;
        assert_eq!(status, reply_status);
    };

    // Host 1 receives two accepted deliveries for the same repo (different case).
    for (body, reply_status) in [
        (
            br#"{"repository":{"full_name":"Sheprd-Labs/Private-One"}}"#.to_vec(),
            202,
        ),
        (
            br#"{"repository":{"full_name":"sheprd-labs/private-one"}}"#.to_vec(),
            200,
        ),
    ] {
        let sent = tokio::spawn(deliver(
            app.clone(),
            address(&first),
            "application/json",
            body,
            reply_status,
        ));
        let (computer, ..) = accept(&hub, &mut first_listener).await;
        reply(computer, reply_status).await;
        sent.await.unwrap();
    }

    // Host 2 receives a form-encoded delivery for the same repo and a JSON delivery for a second repo.
    let form_body =
        b"payload=%7B%22repository%22%3A%7B%22full_name%22%3A%22sheprd-labs%2Fprivate-one%22%7D%7D"
            .to_vec();
    for (content_type, body) in [
        ("application/x-www-form-urlencoded", form_body),
        (
            "application/json; charset=utf-8",
            br#"{"repository":{"full_name":"sheprd-labs/private-two"}}"#.to_vec(),
        ),
    ] {
        let sent = tokio::spawn(deliver(
            app.clone(),
            address(&second),
            content_type,
            body,
            202,
        ));
        let (computer, ..) = accept(&hub, &mut second_listener).await;
        reply(computer, 202).await;
        sent.await.unwrap();
    }

    // Rejected deliveries (401/404) do not count as forwarded or poison distinct repos.
    for reply_status in [401, 404] {
        let sent = tokio::spawn(deliver(
            app.clone(),
            address(&first),
            "application/json",
            br#"{"repository":{"full_name":"spoofed/untrusted-repo"}}"#.to_vec(),
            reply_status,
        ));
        let (computer, ..) = accept(&hub, &mut first_listener).await;
        reply(computer, reply_status).await;
        sent.await.unwrap();
    }

    let text = hub.exposition();
    for line in [
        "relay_webhooks_forwarded_total 4",
        "sheprd_relay_webhooks_forwarded_total 4",
        "relay_webhook_hosts 2",
        "sheprd_relay_webhook_hosts 2",
        "relay_webhook_active_hosts{window=\"24h\"} 2",
        "relay_webhook_active_hosts{window=\"7d\"} 2",
        "relay_webhook_repositories 2",
        "sheprd_relay_webhook_repositories 2",
        "relay_webhook_active_repositories{window=\"24h\"} 2",
        "relay_webhook_active_repositories{window=\"7d\"} 2",
    ] {
        assert!(
            text.lines().any(|candidate| candidate == line),
            "missing {line}\n{text}"
        );
    }
    for private in [
        first.to_string(),
        second.to_string(),
        "private-one".to_owned(),
        "private-two".to_owned(),
        "untrusted-repo".to_owned(),
    ] {
        assert!(!text.contains(&private), "{private} leaked in metrics");
    }
}

/// Whether the metrics have `line`.
fn counted(hub: &Hub, line: &str) -> bool {
    hub.exposition().lines().any(|one| one == line)
}

/// Sends `count` small webhooks to `route` at once.
fn burst(app: &axum::Router, route: &RouteId, count: usize) -> Vec<tokio::task::JoinHandle<u16>> {
    (0..count)
        .map(|_| {
            let app = app.clone();
            let request = post(&address(route), "application/json", vec![b'x'; 13 * 1024]);
            tokio::spawn(async move { send(&app, request).await })
        })
        .collect()
}

#[tokio::test]
async fn a_burst_waits_its_turn_instead_of_being_refused() {
    let (app, hub) = relay(true);
    let route = RouteId::from_bytes([1; 32]);
    let mut listener = listening(&hub, route);
    // What one push of a large CI sends, before the computer answers any.
    let sent = burst(&app, &route, 100);
    tokio::time::sleep(Duration::from_millis(50)).await;
    for _ in 0..100 {
        let taken = tokio::time::timeout(Duration::from_secs(2), accept(&hub, &mut listener));
        let Ok((computer, ..)) = taken.await else {
            break;
        };
        reply(computer, 202).await;
    }
    let mut refused = 0;
    for one in sent {
        refused += usize::from(one.await.unwrap() != 202);
    }
    assert_eq!(refused, 0);
    assert!(counted(
        &hub,
        "relay_webhooks_total{outcome=\"accepted\"} 100"
    ));
    assert!(counted(&hub, "relay_webhooks_waited_total 0"));
}

#[tokio::test]
async fn a_webhook_waits_for_room_its_computers_other_sessions_took() {
    let options = Options {
        webhooks: true,
        public_host: Some("relay.example".into()),
        limits: Limits {
            max_sessions_per_ip: 2,
            ..Limits::default()
        },
        ..Options::default()
    };
    let (app, hub) = app(&options, None).unwrap();
    let app = app.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
    let home = "203.0.113.70".parse().unwrap();
    let route = RouteId::from_bytes([1; 32]);
    let mut listener = hub.register(route, home).unwrap();
    listener.set_dial_keys(&[public(&hooks_dial_key(&SECRET))]);
    // Another computer behind the same address, whose sessions take all of it.
    let other = RouteId::from_bytes([2; 32]);
    let second = hub.register(other, home).unwrap();
    second.set_dial_keys(&[public(&phone())]);
    let held = [(); 2].map(|()| hub.dial(other, public(&phone()), home).unwrap().unwrap());
    let sent = burst(&app, &route, 1).remove(0);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!sent.is_finished(), "it waits for room");
    let room = hub.room(&route, &public(&hooks_dial_key(&SECRET)), home);
    assert_eq!((room.address_sessions, room.route_sessions), (2, 0));
    drop(held);
    let (computer, ..) = accept(&hub, &mut listener).await;
    reply(computer, 202).await;
    assert_eq!(sent.await.unwrap(), 202);
}

#[tokio::test(start_paused = true)]
async fn a_webhook_no_room_comes_for_is_refused_before_github_gives_up() {
    let options = Options {
        webhooks: true,
        public_host: Some("relay.example".into()),
        limits: Limits {
            max_sessions_per_ip: 1,
            ..Limits::default()
        },
        ..Options::default()
    };
    let (app, hub) = app(&options, None).unwrap();
    let app = app.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
    let home = "203.0.113.71".parse().unwrap();
    let route = RouteId::from_bytes([1; 32]);
    let listener = hub.register(route, home).unwrap();
    listener.set_dial_keys(&[public(&hooks_dial_key(&SECRET)), public(&phone())]);
    let _held = hub.dial(route, public(&phone()), home).unwrap().unwrap();
    let started = tokio::time::Instant::now();
    let sent = burst(&app, &route, 1).remove(0);
    assert_eq!(sent.await.unwrap(), 503);
    let waited = started.elapsed();
    assert!(waited > Duration::from_secs(4) && waited < Duration::from_secs(9));
    assert!(counted(&hub, "relay_webhooks_total{outcome=\"busy\"} 1"));
    assert!(counted(&hub, "relay_webhooks_waited_total 1"));
}

#[tokio::test(start_paused = true)]
async fn a_webhook_that_waited_for_room_and_then_ran_out_of_time_counts_as_both() {
    let options = Options {
        webhooks: true,
        public_host: Some("relay.example".into()),
        limits: Limits {
            max_sessions_per_ip: 1,
            ..Limits::default()
        },
        ..Options::default()
    };
    let (app, hub) = app(&options, None).unwrap();
    let app = app.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
    let home = "203.0.113.72".parse().unwrap();
    let route = RouteId::from_bytes([1; 32]);
    let listener = hub.register(route, home).unwrap();
    listener.set_dial_keys(&[public(&hooks_dial_key(&SECRET)), public(&phone())]);
    let held = hub.dial(route, public(&phone()), home).unwrap().unwrap();
    let sent = burst(&app, &route, 1).remove(0);
    tokio::time::sleep(Duration::from_secs(1)).await;
    // There is room now, but the computer never takes the session.
    drop(held);
    assert_eq!(sent.await.unwrap(), 504);
    assert!(counted(&hub, "relay_webhooks_total{outcome=\"timeout\"} 1"));
    assert!(counted(&hub, "relay_webhooks_waited_total 1"));
}
