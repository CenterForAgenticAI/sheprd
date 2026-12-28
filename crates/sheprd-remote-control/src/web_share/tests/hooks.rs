//! Webhooks through a real relay on loopback (`docs/webhooks-plan.md`,
//! phase 1): a sender reaches the hooks name, TLS ends here, and the
//! delivery reaches the automation daemon's socket, here a stand-in that
//! records it. Everything else is refused, and the web app is not on the
//! web when only webhooks are.

use super::{issued, unreachable_ca, web_relay};
use crate::control::WebShareState;
use crate::hooks::{Answer, Delivery, TOKEN_LEN, read_delivery, write_answer};
use crate::relay::{Relays, tests::served};
use crate::web::tests::state;
use crate::web_share::{Serves, WebShare, store::Store};
use sheprd_relay::{
    Endpoint,
    web_share::{HostLabel, Zone},
};
use std::{
    os::unix::net::UnixListener,
    path::Path,
    sync::{Arc, mpsc},
    time::{Duration, SystemTime},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::watch,
};

/// A stand-in automation daemon: answers each delivery `status` and sends
/// what it read to the returned channel.
fn automation(socket: &Path, status: u16) -> mpsc::Receiver<(Delivery, Vec<u8>)> {
    let listener = UnixListener::bind(socket).unwrap();
    let (seen, read) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            if let Ok(delivery) = read_delivery(&mut stream) {
                let _ = write_answer(&mut stream, Answer { status });
                let _ = seen.send(delivery);
            }
        }
    });
    read
}

/// Sends `request` to `name` through the relay's web port, trusting `root`,
/// and returns the response's status line.
async fn send(
    web_port: std::net::SocketAddr,
    name: &str,
    root: &rustls::pki_types::CertificateDer<'static>,
    request: &[u8],
) -> String {
    let mut tls = super::browse_at(web_port, name, root.clone()).await;
    let _ = tls.write_all(request).await;
    let mut response = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), tls.read_to_end(&mut response)).await;
    String::from_utf8_lossy(&response)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn post(name: &str, path: &str, content_type: &str, body: &str) -> Vec<u8> {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {name}\r\nContent-Type: {content_type}\r\n\
         X-GitHub-Event: ping\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signed_sender_reaches_the_automation_daemon_and_nothing_else_does() {
    let (http, web_port, _) = web_relay().await;
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::parse(&format!("http://{http}")).unwrap();
    let relays = Relays::load(dir.path(), vec![endpoint.into()]).unwrap();
    let host = HostLabel::of(&relays.route());
    let zone = Zone::parse(super::ZONE).unwrap();
    let (root, chain, key) = issued(
        &[zone.wildcard(&host)],
        SystemTime::now() - Duration::from_secs(60),
        90,
    );
    let ca = unreachable_ca();
    Store::new(dir.path())
        .keep_certificate(&ca.url, &chain, &key)
        .unwrap();
    let socket = dir.path().join("hooks.sock");
    let deliveries = automation(&socket, 202);
    let serves = Serves {
        ui: false,
        hooks: Some(socket.clone()),
    };
    let web = Arc::new(WebShare::serving(dir.path(), ca, serves).unwrap());
    let relays = Arc::new(relays.with_web_share(Some(Arc::clone(&web))));
    let mut shared = state(dir.path());
    Arc::get_mut(&mut shared).unwrap().relay = Some(Arc::clone(&relays));
    let (_stop, stopped) = watch::channel(false);
    relays.start(served(dir.path(), &shared).0, stopped);
    super::ready(&web).await;

    // Only webhooks are on: no web app status, origin, or name.
    assert_eq!(web.ui_status(), None);
    assert_eq!(web.origin(), None);
    let Some(WebShareState::Ready { url, .. }) = web.hooks_status() else {
        panic!("webhooks are not ready: {:?}", web.hooks_status());
    };
    let name = url
        .strip_prefix("https://")
        .and_then(|rest| rest.strip_suffix("/h/"))
        .unwrap()
        .to_owned();
    assert!(name.ends_with(&format!(".{host}.{zone}")), "{name}");
    assert_ne!(name, web.name(&zone, &host));

    let token = "k".repeat(TOKEN_LEN);
    let path = format!("/h/{token}?source=test");
    let body = r#"{"zen":"Keep it logically awesome."}"#;
    let status = send(
        web_port,
        &name,
        &root,
        &post(&name, &path, "application/json", body),
    )
    .await;
    assert_eq!(status, "HTTP/1.1 202 Accepted");
    let (delivery, read) = deliveries.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(delivery.token, token);
    assert_eq!(delivery.query.as_deref(), Some("source=test"));
    assert!(delivery.sender.is_some());
    assert!(
        delivery
            .headers
            .contains(&("x-github-event".into(), "ping".into()))
    );
    assert_eq!(read, body.as_bytes());

    // Refused here, before the automation daemon hears of them.
    let refused: [(Vec<u8>, &str); 5] = [
        (
            format!("GET {path} HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n")
                .into_bytes(),
            "HTTP/1.1 404 Not Found",
        ),
        (
            post(&name, "/", "application/json", "{}"),
            "HTTP/1.1 404 Not Found",
        ),
        (
            post(&name, "/h/short", "application/json", "{}"),
            "HTTP/1.1 404 Not Found",
        ),
        (
            post(&name, &format!("/h/{token}/more"), "application/json", "{}"),
            "HTTP/1.1 404 Not Found",
        ),
        (
            post(&name, &path, "text/html", "{}"),
            "HTTP/1.1 415 Unsupported Media Type",
        ),
    ];
    for (request, wanted) in refused {
        assert_eq!(send(web_port, &name, &root, &request).await, wanted);
    }
    let huge = format!(
        "POST {path} HTTP/1.1\r\nHost: {name}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        crate::hooks::MAX_BODY + 1
    );
    assert_eq!(
        send(web_port, &name, &root, huge.as_bytes()).await,
        "HTTP/1.1 413 Payload Too Large"
    );
    assert!(
        deliveries.try_recv().is_err(),
        "a refused request reached the socket"
    );

    // The web app's name is closed when only webhooks are on.
    let ui = web.name(&zone, &host);
    let request = format!("GET / HTTP/1.1\r\nHost: {ui}\r\nConnection: close\r\n\r\n");
    assert_eq!(send(web_port, &ui, &root, request.as_bytes()).await, "");

    // With the automation daemon gone, the sender hears 503 and may retry.
    std::fs::remove_file(&socket).unwrap();
    let status = send(
        web_port,
        &name,
        &root,
        &post(&name, &path, "application/json", body),
    )
    .await;
    assert_eq!(status, "HTTP/1.1 503 Service Unavailable");
}

/// A relay without a web zone, taking webhooks at its own name if `on`.
async fn plain_relay(on: bool) -> std::net::SocketAddr {
    let (http, _, _) = crate::relay::tests::relay_with(sheprd_relay::Options {
        metrics: None,
        public_host: Some("relay.example".into()),
        webhooks: on,
        ..sheprd_relay::Options::default()
    })
    .await;
    http
}

/// What [`receiving`] starts: the share, what its automation daemon was
/// handed, and what stops it.
type Receiving = (
    Arc<WebShare>,
    mpsc::Receiver<(Delivery, Vec<u8>)>,
    watch::Sender<bool>,
);

/// This computer listening on `endpoint` with webhooks on, handing them to
/// a stand-in automation daemon; dropping the sender stops it.
fn receiving(dir: &Path, endpoint: Endpoint, status: u16) -> Receiving {
    receiving_with(dir, endpoint, status, state(dir)).0
}

/// As [`receiving`], for a computer whose state is `shared`, handed back.
fn receiving_with(
    dir: &Path,
    endpoint: Endpoint,
    status: u16,
    mut shared: crate::web::Shared,
) -> (Receiving, crate::web::Shared) {
    let socket = dir.join("hooks.sock");
    let _ = std::fs::remove_file(&socket);
    let deliveries = automation(&socket, status);
    let serves = Serves {
        ui: false,
        hooks: Some(socket),
    };
    let web = Arc::new(WebShare::serving(dir, unreachable_ca(), serves).unwrap());
    let relays = Arc::new(
        Relays::load(dir, vec![endpoint.into()])
            .unwrap()
            .with_web_share(Some(Arc::clone(&web))),
    );
    Arc::get_mut(&mut shared).unwrap().relay = Some(Arc::clone(&relays));
    let (stop, stopped) = watch::channel(false);
    relays.start(served(dir, &shared).0, stopped);
    ((web, deliveries, stop), shared)
}

async fn becomes(web: &WebShare, wanted: impl Fn(&WebShareState) -> bool) -> WebShareState {
    for _ in 0..400 {
        if let Some(state) = web.hooks_status().filter(&wanted) {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("webhooks never got there: {:?}", web.hooks_status());
}

/// Posts `body` to the relay in the clear, as its proxy would.
async fn post_to_relay(http: std::net::SocketAddr, path: &str, body: &str) -> String {
    let mut tcp = tokio::net::TcpStream::connect(http).await.unwrap();
    tcp.write_all(&post("relay.example", path, "application/json", body))
        .await
        .unwrap();
    let mut response = Vec::new();
    let read = tcp.read_to_end(&mut response);
    tokio::time::timeout(Duration::from_secs(15), read)
        .await
        .unwrap()
        .unwrap();
    let response = String::from_utf8_lossy(&response).into_owned();
    response.lines().next().unwrap_or_default().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_without_a_zone_hands_webhooks_over_at_its_own_name() {
    let http = plain_relay(true).await;
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::parse(&format!("http://{http}")).unwrap();
    let (web, deliveries, stop) = receiving(dir.path(), endpoint.clone(), 202);
    let relayed = |state: &WebShareState| matches!(state, WebShareState::Relayed { .. });
    let WebShareState::Relayed { url } = becomes(&web, relayed).await else {
        unreachable!()
    };
    assert_eq!(web.ui_status(), None);
    let base = url.strip_prefix(&endpoint.to_string()).unwrap().to_owned();
    let path = format!("{base}{}?source=test", "k".repeat(TOKEN_LEN));
    // The keys are named just after the address is known.
    let mut status = String::new();
    for _ in 0..100 {
        status = post_to_relay(http, &path, r#"{"zen":"x"}"#).await;
        if !status.contains("503") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(status, "HTTP/1.1 202 Accepted");
    let (delivery, body) = deliveries.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(delivery.token, "k".repeat(TOKEN_LEN));
    assert_eq!(delivery.query.as_deref(), Some("source=test"));
    assert!(
        delivery
            .headers
            .contains(&("x-github-event".into(), "ping".into()))
    );
    assert_eq!(body, br#"{"zen":"x"}"#);

    // Once remote control stops, the address answers "try again", and it is
    // the same one when it is back.
    let _ = stop.send(true);
    becomes(&web, |state| *state == WebShareState::Waiting).await;
    for _ in 0..100 {
        status = post_to_relay(http, &path, "{}").await;
        if status.contains("503") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(status.contains("503"), "{status}");
    let (web, _deliveries, _stop) = receiving(dir.path(), endpoint, 202);
    assert_eq!(becomes(&web, relayed).await, WebShareState::Relayed { url });
}

#[tokio::test(flavor = "multi_thread")]
async fn webhooks_say_so_while_paired_devices_take_every_dial_key() {
    let http = plain_relay(true).await;
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::parse(&format!("http://{http}")).unwrap();
    let shared = state(dir.path());
    let max = u8::try_from(sheprd_relay::wire::MAX_DIAL_KEYS).unwrap();
    let devices = crate::relay::tests::dial_keys::pair(&shared, max);
    let ((web, _deliveries, _stop), shared) = receiving_with(dir.path(), endpoint, 202, shared);
    let full = |state: &WebShareState| matches!(state, WebShareState::Failed { url: None, .. });
    becomes(&web, full).await;
    // Removing a device makes room, without listening again.
    assert!(shared.auth().revoke(&devices[0]).unwrap());
    becomes(&web, |state| matches!(state, WebShareState::Relayed { .. })).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_that_takes_no_webhooks_says_so() {
    let http = plain_relay(false).await;
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::parse(&format!("http://{http}")).unwrap();
    let relay = endpoint.to_string();
    let (web, _deliveries, _stop) = receiving(dir.path(), endpoint, 202);
    let no_zone = becomes(&web, |state| *state != WebShareState::Waiting).await;
    assert_eq!(no_zone, WebShareState::NoZone { relay });
}

#[test]
fn each_relay_gets_a_webhooks_address_of_its_own() {
    use crate::web_share::hooks::Address;
    let route = sheprd_relay::RouteId::from_bytes([1; 32]);
    let at = |secret: u8, relay: &str| {
        Address::new(&[secret; 32], &Endpoint::parse(relay).unwrap(), &route)
    };
    let first = at(7, "https://a.example");
    assert_eq!(first, at(7, "https://a.example"));
    for other in [at(7, "https://b.example"), at(8, "https://a.example")] {
        assert_ne!(first.key, other.key);
    }
    // What the fleet is told names the route, never the secret.
    let host = crate::hooks::base_host(&first.url).unwrap();
    assert_eq!(host, format!("a.example/hooks/{route}"));
}
