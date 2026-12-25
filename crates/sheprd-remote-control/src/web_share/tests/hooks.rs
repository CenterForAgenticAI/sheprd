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
