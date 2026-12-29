//! Serves a page as a web share, as a computer would:
//! `web_share ENDPOINT ZONE SHARE CA_PEM`.
//!
//! It listens on the relay at ENDPOINT over QUIC with a fresh key, turns
//! web shares on, and serves HTTPS at `SHARE.HOST.ZONE`, ending each
//! browser's TLS itself: the relay only carries the bytes. Its certificate
//! comes from a throwaway local CA, written to CA_PEM for the browser to
//! trust, standing in for the Let's Encrypt wildcard a real computer gets
//! through DNS-01 (`Listener::set_acme`). For demos and other apps' authors;
//! Sheprd's own computer side lives in `sheprd-remote-control`.

use p256::ecdsa::SigningKey;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sheprd_relay::{
    Endpoint,
    client::{self, Arrival, Listener, Visitor},
    web_share::{HostLabel, Zone},
};
use std::{process::ExitCode, sync::Arc, time::Duration};
use time::OffsetDateTime;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::TlsAcceptor;

type Failure = Box<dyn std::error::Error + Send + Sync>;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [endpoint, zone, share, ca_out] = args.as_slice() else {
        eprintln!("usage: web_share ENDPOINT ZONE SHARE CA_PEM");
        return ExitCode::from(2);
    };
    match run(endpoint, zone, share, ca_out).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("web_share: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(endpoint: &str, zone: &str, share: &str, ca_out: &str) -> Result<(), Failure> {
    let endpoint = Endpoint::parse(endpoint)?;
    let zone = Zone::parse(zone).ok_or("not a DNS zone")?;
    let mut secret = [0; 32];
    getrandom::fill(&mut secret)?;
    let key = SigningKey::from_slice(&secret)?;
    let connection = client::reach(&endpoint).await?;
    let mut listener = Listener::listen(connection, &key, b"").await?;
    listener.set_web(true).await?;
    let host = HostLabel::of(&listener.route());
    let name = zone.share_name(share, &host);
    let acceptor = TlsAcceptor::from(Arc::new(certificate(&zone, &host, ca_out)?));
    println!("listening on route {}", listener.route());
    println!("certificate for {}", zone.wildcard(&host));
    println!("https://{name}/");
    let name: Arc<str> = name.into();
    loop {
        let pending = listener.next_stream().await?;
        let acceptor = acceptor.clone();
        let name = Arc::clone(&name);
        tokio::spawn(async move {
            match pending.arrival().await {
                Ok(Arrival::Web(visitor)) => {
                    if let Err(error) = serve(visitor, acceptor, &name).await {
                        eprintln!("a browser's request failed: {error}");
                    }
                }
                Ok(Arrival::Dial(_)) => eprintln!("a device dialed; this example takes browsers"),
                // This example never asks for refusal notices.
                Ok(Arrival::Refused(_)) => {}
                Err(error) => eprintln!("a stream from the relay failed: {error}"),
            }
        });
    }
}

/// A local CA, written to `ca_out`, and the share's wildcard from it.
fn certificate(
    zone: &Zone,
    host: &HostLabel,
    ca_out: &str,
) -> Result<rustls::ServerConfig, Failure> {
    let now = OffsetDateTime::now_utc();
    let mut ca = CertificateParams::new(Vec::<String>::new())?;
    ca.distinguished_name
        .push(DnType::CommonName, "web_share example CA");
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca.not_before = now - Duration::from_secs(3_600);
    ca.not_after = now + Duration::from_secs(7 * 24 * 3_600);
    let ca_key = KeyPair::generate()?;
    let ca_certificate = ca.self_signed(&ca_key)?;
    std::fs::write(ca_out, ca_certificate.pem())?;
    let issuer = Issuer::new(ca, ca_key);

    let mut leaf = CertificateParams::new(vec![zone.wildcard(host)])?;
    leaf.distinguished_name
        .push(DnType::CommonName, zone.wildcard(host));
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    leaf.not_before = now - Duration::from_secs(3_600);
    leaf.not_after = now + Duration::from_secs(90 * 24 * 3_600);
    let leaf_key = KeyPair::generate()?;
    let leaf_certificate = leaf.signed_by(&leaf_key, &issuer)?;

    let chain = vec![
        CertificateDer::from(leaf_certificate.der().to_vec()),
        CertificateDer::from(ca_certificate.der().to_vec()),
    ];
    let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(chain, private)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

/// Ends one browser's TLS and answers its requests with a page saying
/// what happened, until it closes the connection.
async fn serve(visitor: Visitor, acceptor: TlsAcceptor, name: &str) -> Result<(), Failure> {
    let address = visitor.address;
    let io = tokio::io::join(visitor.recv, visitor.send);
    let mut tls = acceptor.accept(io).await?;
    let protocol = tls
        .get_ref()
        .1
        .protocol_version()
        .map_or_else(|| "TLS".to_owned(), |version| format!("{version:?}"));
    loop {
        let Some(path) = request(&mut tls).await? else {
            return Ok(());
        };
        let body = page(name, &path, address, &protocol);
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\n\r\n{body}",
            body.len()
        );
        tls.write_all(response.as_bytes()).await?;
        tls.flush().await?;
    }
}

/// The path of the next request, once its headers are in, or `None` when
/// the browser closed the connection.
async fn request(tls: &mut (impl AsyncReadExt + Unpin)) -> Result<Option<String>, Failure> {
    let mut head = Vec::new();
    let mut byte = [0; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if tls.read(&mut byte).await? == 0 {
            return Ok(None);
        }
        head.push(byte[0]);
        if head.len() > 16 * 1024 {
            return Err("request headers too long".into());
        }
    }
    let text = String::from_utf8_lossy(&head);
    let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
    Ok(Some(path))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn page(name: &str, path: &str, visitor: std::net::SocketAddr, protocol: &str) -> String {
    let (name, path) = (escape(name), escape(path));
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Served through a Sheprd relay</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
body {{ font: 16px/1.5 -apple-system, system-ui, sans-serif; margin: 0; background: #0f1115; color: #e6e8ee; }}
main {{ max-width: 760px; margin: 64px auto; padding: 0 24px; }}
h1 {{ font-size: 30px; margin: 0 0 8px; }}
p.lede {{ color: #9aa3b2; margin: 0 0 32px; }}
.path {{ display: flex; gap: 10px; align-items: center; flex-wrap: wrap; margin: 0 0 32px; }}
.node {{ background: #1a1e26; border: 1px solid #2a303b; border-radius: 10px; padding: 10px 14px; }}
.node b {{ display: block; font-size: 13px; color: #9aa3b2; font-weight: 500; }}
.arrow {{ color: #5b6475; }}
.lock {{ color: #57d38c; }}
dl {{ display: grid; grid-template-columns: max-content 1fr; gap: 8px 20px; background: #1a1e26; border: 1px solid #2a303b; border-radius: 12px; padding: 20px; }}
dt {{ color: #9aa3b2; }}
dd {{ margin: 0; font-family: ui-monospace, Menlo, monospace; font-size: 14px; word-break: break-all; }}
</style></head>
<body><main>
<h1>Served from the computer, through the relay</h1>
<p class="lede">This page's TLS ended on the computer that holds the certificate. The relay read only the server name and carried ciphertext.</p>
<div class="path">
<div class="node"><b>Browser</b>Safari</div><span class="arrow">→ TCP 443 →</span>
<div class="node"><b>Relay</b>routes by SNI</div><span class="arrow">→ QUIC →</span>
<div class="node"><b>Computer</b><span class="lock">holds the key</span></div>
</div>
<dl>
<dt>Share</dt><dd>https://{name}{path}</dd>
<dt>Your address</dt><dd>{visitor}</dd>
<dt>Protocol</dt><dd>{protocol}</dd>
<dt>Certificate</dt><dd>wildcard for this host, issued to the computer</dd>
</dl>
</main></body></html>
"#
    )
}
