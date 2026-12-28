//! Where UDP is blocked, the daemon listens over the relay's WebSocket API:
//! a paired phone still reaches it, and it returns to QUIC once that gets
//! through, leaving open sessions alone.

use super::super::listen::{NextAttempt, next_attempt};
use super::*;
use sheprd_relay::{
    client_ws::{self, Unreachable},
    socket::code,
};

async fn becomes(relays: &Relays, wanted: impl Fn(&RelayStatus) -> bool) {
    for _ in 0..400 {
        if relays.status().values().any(&wanted) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never got there: {:?}", relays.status());
}

async fn ping(https: &mut (impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin)) {
    https
        .write_all(b"GET /api/ping HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut answer = [0; 12];
    let read = https.read_exact(&mut answer);
    tokio::time::timeout(Duration::from_secs(10), read)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&answer, b"HTTP/1.1 200");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_without_udp_is_reached_over_websockets_until_quic_gets_through() {
    // The relay's UDP port is open but answers nothing, as when a network
    // drops UDP on the way.
    let (silent, info) =
        sheprd_relay::bind_quic("127.0.0.1:0".parse().unwrap(), None, None).unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http = tcp.local_addr().unwrap();
    let options = RelayOptions {
        metrics: None,
        public_host: Some(http.to_string()),
        ..RelayOptions::default()
    };
    let (router, hub) = sheprd_relay::app(&options, Some(info)).unwrap();
    tokio::spawn(async move {
        axum::serve(
            tcp,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });

    let dir = tempfile::tempdir().unwrap();
    let mut shared = state(dir.path());
    let endpoint = Endpoint::parse(&format!("http://{http}")).unwrap();
    let relays = Arc::new(Relays::load(dir.path(), vec![endpoint.clone().into()]).unwrap());
    Arc::get_mut(&mut shared).unwrap().relay = Some(Arc::clone(&relays));
    let (_device, token) = signed_in(&shared, 9);
    let phone_tunnel = TunnelKeys::from_secrets([0x51; 32], [0x52; 64]);
    let phone_dial = SigningKey::from_slice(&[0x53; 32]).unwrap();
    let mut enroll = post(
        "/api/relay",
        serde_json::json!({
            "dial": URL_SAFE_NO_PAD.encode(public(&phone_dial)),
            "tunnel": URL_SAFE_NO_PAD.encode(phone_tunnel.identity().x25519()),
        }),
    );
    enroll.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    assert_eq!(send(&shared, enroll).await.0, StatusCode::OK);

    let (_stop, stopped) = watch::channel(false);
    let (served, tls) = served(dir.path(), &shared);
    relays.start(served, stopped);
    becomes(&relays, |status| {
        status.websocket && matches!(status.state, Status::Listening { rtt_ms: None })
    })
    .await;

    // A key no device sent hears nothing of this computer, as over QUIC.
    let route = relays.route();
    let stranger = SigningKey::from_slice(&[0x77; 32]).unwrap();
    assert!(matches!(
        client_ws::dial(&endpoint, &route, &stranger).await,
        Err(client_ws::Error::Refused(
            sheprd_relay::wire::Status::Offline
        ))
    ));

    let session = client_ws::dial(&endpoint, &route, &phone_dial)
        .await
        .unwrap();
    let identity = relays.keys.tunnel.identity();
    let (initiator, first) =
        Initiator::session(&phone_tunnel, &identity, route.as_bytes()).unwrap();
    let tunnel = stream::connect(session, initiator, &first, identity.x25519())
        .await
        .unwrap();
    let mut https = tokio_rustls::TlsConnector::from(Arc::new(tls))
        .connect(ServerName::IpAddress(Ipv4Addr::LOCALHOST.into()), tunnel.io)
        .await
        .unwrap();
    ping(&mut https).await;

    // UDP gets through again: the daemon returns to QUIC.
    tokio::spawn(sheprd_relay::quic::run(silent, hub));
    becomes(&relays, |status| {
        !status.websocket && matches!(status.state, Status::Listening { rtt_ms: Some(_) })
    })
    .await;
    // The session opened before still answers.
    let mut rest = vec![0; 16 * 1024];
    assert_ne!(https.read(&mut rest).await.unwrap(), 0);
    ping(&mut https).await;
}

#[test]
fn a_token_refused_over_a_websocket_is_retried_too_rarely_to_earn_a_ban() {
    let base = Duration::from_secs(2);
    let after = |reason| next_attempt(&Error::Socket(reason), base);
    assert_eq!(
        after(Unreachable::Closed(Some(code::REFUSED))),
        NextAttempt::Wait(Duration::from_secs(60 * 60))
    );
    assert_eq!(
        after(Unreachable::Banned),
        NextAttempt::Wait(Duration::from_secs(60))
    );
    assert_eq!(after(Unreachable::Network), NextAttempt::Wait(base));
}
