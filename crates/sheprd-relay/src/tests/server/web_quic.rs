//! A web share as a computer runs one over QUIC: it turns web shares on,
//! sets its DNS-01 value, and ends a browser's TLS itself, through a relay
//! that only carries the bytes.

use super::{options, signing_key, start_both};
use crate::{
    Limits, Options,
    client::{self, Arrival, Listener},
    web_share::{
        AcmeValue, HostLabel, Zone,
        edge::{Edge, run},
    },
    wire::Status,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use std::sync::Arc;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

const ZONE: &str = "fra1.sheprd-relay.dev";

#[tokio::test]
async fn a_browser_and_a_computer_speak_tls_through_the_relay_it_cannot_read() {
    let zone = Zone::parse(ZONE).unwrap();
    let options = Options {
        web_zone: Some(zone.clone()),
        ..options(Limits::default())
    };
    let relay = start_both(&options).await;
    let edge = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let edge_address = edge.local_addr().unwrap();
    let state = Edge {
        hub: Arc::clone(&relay.hub),
        zone: zone.clone(),
        fallback: None,
    };
    tokio::spawn(run(edge, Arc::new(state)));

    let key = signing_key(180);
    let connection = client::connect(relay.quic, relay.pin).await.unwrap();
    let mut listener = Listener::listen(connection, &key, b"").await.unwrap();
    let host = HostLabel::of(&listener.route());
    // A challenge needs web shares on first.
    let value = AcmeValue::parse(&"Z".repeat(43)).unwrap();
    assert!(matches!(
        listener.set_acme(Some(value)).await,
        Err(client::Error::Refused(Status::Offline))
    ));
    listener.set_web(true).await.unwrap();
    listener.set_acme(Some(value)).await.unwrap();
    assert_eq!(relay.hub.acme_value(&host), Some(value));

    // The computer's own certificate for the share, which the relay never sees.
    let name = zone.share_name("app", &host);
    let certified = rcgen::generate_simple_self_signed(vec![name.clone()]).unwrap();
    let certificate = CertificateDer::from(certified.cert.der().to_vec());
    let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified.signing_key.serialize_der(),
    ));
    let server = rustls::ServerConfig::builder_with_provider(crate::pin::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.clone()], private)
        .unwrap();
    let computer = tokio::spawn(async move {
        let pending = listener.next_stream().await.unwrap();
        let Arrival::Web(visitor) = pending.arrival().await.unwrap() else {
            panic!("expected a browser");
        };
        let io = tokio::io::join(visitor.recv, visitor.send);
        let mut tls = TlsAcceptor::from(Arc::new(server))
            .accept(io)
            .await
            .unwrap();
        let mut request = [0; 4];
        tls.read_exact(&mut request).await.unwrap();
        assert_eq!(&request, b"ping");
        tls.write_all(b"pong").await.unwrap();
        tls.flush().await.unwrap();
        (listener, visitor.address, tls)
    });

    let mut roots = rustls::RootCertStore::empty();
    roots.add(certificate).unwrap();
    let browser = rustls::ClientConfig::builder_with_provider(crate::pin::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tcp = TcpStream::connect(edge_address).await.unwrap();
    let local = tcp.local_addr().unwrap();
    let mut tls = TlsConnector::from(Arc::new(browser))
        .connect(ServerName::try_from(name).unwrap(), tcp)
        .await
        .unwrap();
    tls.write_all(b"ping").await.unwrap();
    let mut reply = [0; 4];
    tls.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"pong");
    let (_listener, visitor, _tls) = computer.await.unwrap();
    assert_eq!(visitor, local);
}
