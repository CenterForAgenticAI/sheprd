//! Taking one host's web shares down while the relay runs.

use super::{public, signing_key};
use crate::{
    Limits, RouteId,
    hub::{Access, BlockList, DialRefusal, Hub, WebCounts},
    metrics::Visit,
    serve::reload_web_blocks,
    tests::web_share::rustls_hello,
    web_share::{AcmeValue, HostLabel, Zone, edge::Edge},
    wire::Status,
};
use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const LISTENER: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1));

fn zone() -> Zone {
    Zone::parse("fra1.sheprd-relay.dev").unwrap()
}

fn hub() -> Arc<Hub> {
    Arc::new(Hub::new(Limits::default(), Access::Open).with_web_zone(Some(zone())))
}

fn route(seed: u8) -> RouteId {
    RouteId::of(signing_key(seed).verifying_key())
}

fn host(seed: u8) -> HostLabel {
    HostLabel::of(&route(seed))
}

fn visitor() -> SocketAddr {
    SocketAddr::from(([203, 0, 113, 1], 50_000))
}

fn acme() -> AcmeValue {
    AcmeValue::parse(&"v".repeat(43)).unwrap()
}

#[test]
fn a_block_file_takes_labels_names_and_urls() {
    let (one, two, three) = (host(1), host(2), host(3));
    let text = format!(
        "# taken down\n\n{one}  # phishing\n{}\nhttps://Share.{three}.fra1.sheprd-relay.dev:443/login?x=1\n\
         https://{one}.example.org/\nnot-a-host\n{one}.sfo3.sheprd-relay.dev\nfra1.sheprd-relay.dev\n",
        zone().share_name("app", &two).to_ascii_uppercase(),
    );
    let list = BlockList::parse(&text, &zone());
    assert_eq!(list.hosts, HashSet::from([one, two, three]));
    // Another domain, no label, another relay's zone, and the zone itself.
    assert_eq!(list.bad_lines, vec![6, 7, 8, 9]);
}

#[tokio::test]
async fn blocking_a_host_ends_its_browsers_and_no_one_elses() {
    let hub = hub();
    let blocked = hub.register(route(1), LISTENER).unwrap();
    let other = hub.register(route(2), LISTENER).unwrap();
    let device = signing_key(9);
    for listener in [&blocked, &other] {
        assert_eq!(listener.set_web(true), Status::Ok);
        assert_eq!(listener.set_acme(Some(acme())), Status::Ok);
    }
    blocked.set_dial_keys(&[public(&device)]);
    let browser = hub.web_dial(route(1), visitor()).unwrap().unwrap();
    let browser = hub.open(browser.slot).unwrap();
    // Accepted by the listener, but not yet open when the block comes.
    let waiting = hub.web_dial(route(1), visitor()).unwrap().unwrap();
    let neighbour = hub.web_dial(route(2), visitor()).unwrap().unwrap();
    let neighbour = hub.open(neighbour.slot).unwrap();
    let owner = hub
        .dial(route(1), public(&device), LISTENER)
        .unwrap()
        .unwrap();
    let owner = hub.open(owner.slot).unwrap();

    hub.set_web_blocks(HashSet::from([host(1)]));
    let ended = tokio::time::timeout(Duration::from_secs(1), browser.revoked());
    assert!(ended.await.is_ok());
    assert!(hub.open(waiting.slot).is_none());
    for kept in [&neighbour, &owner] {
        let ended = tokio::time::timeout(Duration::from_millis(50), kept.revoked());
        assert!(ended.await.is_err());
    }
    assert_eq!(hub.web_route(&host(1)), None);
    assert_eq!(hub.acme_value(&host(1)), None);
    assert!(matches!(
        hub.web_dial(route(1), visitor()).unwrap(),
        Err(DialRefusal::Offline)
    ));
    assert_eq!(blocked.set_acme(Some(acme())), Status::Busy);
    assert_eq!(hub.web_route(&host(2)), Some(route(2)));
    assert_eq!(hub.acme_value(&host(2)), Some(acme()));
    // Its owner's devices still dial it.
    assert!(
        hub.dial(route(1), public(&device), LISTENER)
            .unwrap()
            .is_ok()
    );
    assert_eq!(
        hub.web_counts(),
        WebCounts {
            blocked: 1,
            certificates: 2,
            hosts: 2
        }
    );
}

#[test]
fn a_block_outlasts_reconnecting_and_lifts_without_one() {
    let hub = hub();
    let listener = hub.register(route(1), LISTENER).unwrap();
    assert_eq!(listener.set_web(true), Status::Ok);
    hub.set_web_blocks(HashSet::from([host(1)]));
    // Lifted: the listener that had web shares on is back, unasked.
    hub.set_web_blocks(HashSet::new());
    assert_eq!(hub.web_route(&host(1)), Some(route(1)));
    // One that comes back while blocked is told to try later, and may.
    hub.set_web_blocks(HashSet::from([host(1)]));
    let listener = hub.register(route(1), LISTENER).unwrap();
    assert_eq!(listener.set_web(true), Status::Busy);
    assert_eq!(listener.set_web(false), Status::Ok);
    hub.set_web_blocks(HashSet::new());
    assert_eq!(hub.web_route(&host(1)), None);
    assert_eq!(listener.set_web(true), Status::Ok);
}

#[test]
fn a_block_file_applies_while_running_and_losing_it_unblocks_no_one() {
    let hub = hub();
    let name = format!("sheprd-relay-web-hosts-{}", std::process::id());
    let file = std::env::temp_dir().join(name);
    let mut last = None;
    // Not there yet: nothing is blocked, and nothing fails.
    reload_web_blocks(&hub, &zone(), &file, &mut last);
    assert!(!hub.web_blocked(&host(1)));
    std::fs::write(&file, format!("{}\n", host(1))).unwrap();
    reload_web_blocks(&hub, &zone(), &file, &mut last);
    assert!(hub.web_blocked(&host(1)));
    std::fs::remove_file(&file).unwrap();
    reload_web_blocks(&hub, &zone(), &file, &mut last);
    assert!(hub.web_blocked(&host(1)));
    std::fs::write(&file, "# none\n").unwrap();
    reload_web_blocks(&hub, &zone(), &file, &mut last);
    std::fs::remove_file(&file).unwrap();
    assert!(!hub.web_blocked(&host(1)));
}

#[tokio::test]
async fn a_browser_of_a_blocked_host_is_told_the_name_is_unknown() {
    let hub = hub();
    let listener = hub.register(route(1), LISTENER).unwrap();
    assert_eq!(listener.set_web(true), Status::Ok);
    hub.set_web_blocks(HashSet::from([host(1)]));
    let edge = Edge {
        hub: Arc::clone(&hub),
        zone: zone(),
        fallback: None,
    };
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut browser = TcpStream::connect(port.local_addr().unwrap())
        .await
        .unwrap();
    let (stream, peer) = port.accept().await.unwrap();
    let served = tokio::spawn(async move { edge.serve(stream, peer).await });
    browser
        .write_all(&rustls_hello(&zone().share_name("app", &host(1))))
        .await
        .unwrap();
    let mut alert = [0; 7];
    tokio::time::timeout(Duration::from_secs(5), browser.read_exact(&mut alert))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(alert, [0x15, 0x03, 0x03, 0x00, 0x02, 0x02, 0x70]);
    served.await.unwrap();
    let blocked = format!("outcome=\"{}\"}} 1", Visit::Blocked.label());
    assert!(hub.metrics.render().contains(&blocked));
}

#[tokio::test]
async fn the_metrics_count_web_hosts_without_naming_them() {
    use tower::ServiceExt;
    let hub = hub();
    let listener = hub.register(route(1), LISTENER).unwrap();
    assert_eq!(listener.set_web(true), Status::Ok);
    assert_eq!(listener.set_acme(Some(acme())), Status::Ok);
    hub.set_web_blocks(HashSet::from([host(2)]));
    let request = axum::http::Request::get("/metrics")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = crate::serve::metrics_app(hub, None)
        .oneshot(request)
        .await
        .unwrap();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    for line in [
        "relay_web_hosts 1",
        "relay_web_blocked_hosts 1",
        "relay_web_certificate_hosts 1",
    ] {
        assert!(text.lines().any(|found| found == line), "missing {line}");
    }
    for seed in [1, 2] {
        assert!(!text.contains(host(seed).as_str()));
    }
}
