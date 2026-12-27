//! The relay's TCP port for web shares, usually 443: it reads each
//! connection's ClientHello, and only its server name, then either splices
//! a browser to the listener whose share it names, or hands the connection
//! to the relay's own HTTPS (Caddy, in `deploy/relay`) with a PROXY
//! protocol header so the caller's address survives. Bytes are never
//! decrypted here: the listener holds the share's key.

use super::{
    Zone,
    hello::{self, Hello, MAX_HELLO},
};
use crate::{
    bucket::Outcome,
    hub::{Accepted, DialRefusal, Hub},
    metrics::{Fault, Kind, Refused, Stage, Visit},
    splice::{Peer, splice},
};
use axum::body::Bytes;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Instant, timeout},
};

/// How long a caller has to send its whole ClientHello.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// How long reaching the fallback may take.
const FALLBACK_TIMEOUT: Duration = Duration::from_secs(5);
/// A fatal `unrecognized_name` alert (RFC 6066, section 3), so a browser
/// shows that the name is unknown rather than a broken connection.
const UNRECOGNIZED_NAME: [u8; 7] = [0x15, 0x03, 0x03, 0x00, 0x02, 0x02, 0x70];

/// What the edge needs to route a connection.
#[derive(Clone, Debug)]
pub struct Edge {
    pub hub: Arc<Hub>,
    pub zone: Zone,
    /// Where every connection that is not a web share goes, such as the
    /// relay's own name; without one, they are closed.
    pub fallback: Option<Arc<str>>,
}

/// Accepts connections until the listener fails.
pub async fn run(listener: TcpListener, edge: Arc<Edge>) {
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                // Out of descriptors, say: wait rather than spin.
                tracing::warn!(%error, "the web share port could not accept");
                edge.hub.metrics.signals.fault(Fault::Accept);
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let edge = Arc::clone(&edge);
        tokio::spawn(async move { edge.serve(stream, peer).await });
    }
}

impl Edge {
    /// Routes one connection.
    pub async fn serve(&self, mut stream: TcpStream, peer: SocketAddr) {
        let hub = &self.hub;
        let address = peer.ip();
        if hub.is_banned(address) {
            hub.metrics.refuse(Some(Kind::Web), Refused::Banned);
            return;
        }
        let Ok(_permit) = hub.admit(address, Kind::Web) else {
            return;
        };
        let _ = stream.set_nodelay(true);
        let Ok((read, hello)) = timeout(HELLO_TIMEOUT, read_hello(&mut stream)).await else {
            hub.metrics.signals.timed_out(Stage::WebHello);
            hub.metrics.visit(Visit::NotTls);
            return;
        };
        let name = match hello {
            Hello::Name(name) => Some(name),
            Hello::NoName => None,
            Hello::Need | Hello::NotTls => {
                hub.metrics.visit(Visit::NotTls);
                return;
            }
        };
        match name.as_deref().and_then(|name| self.zone.host_of(name)) {
            Some(host) => {
                // To the browser, a blocked host is an unknown name.
                if hub.web_blocked(&host) {
                    hub.metrics.visit(Visit::Blocked);
                    return refuse(stream).await;
                }
                let Some(route) = hub.web_route(&host) else {
                    hub.metrics.visit(Visit::Offline);
                    return refuse(stream).await;
                };
                self.visit(stream, peer, read, route).await;
            }
            // Under the zone but not a share, such as `HOST.ZONE` alone:
            // nothing the fallback serves either.
            None if name.is_some_and(|name| self.zone.labels_under(&name).is_some()) => {
                hub.metrics.visit(Visit::Offline);
                refuse(stream).await;
            }
            None => match &self.fallback {
                Some(fallback) => {
                    hub.metrics.visit(Visit::Fallback);
                    pass(hub, stream, peer, read, fallback).await;
                }
                None => refuse(stream).await,
            },
        }
    }

    /// Splices a browser to `route`'s listener, as a dial would be.
    async fn visit(&self, stream: TcpStream, peer: SocketAddr, read: Bytes, route: crate::RouteId) {
        let hub = &self.hub;
        let arrived = Instant::now();
        match hub.allow_visit(peer.ip()) {
            Outcome::Allowed => {}
            Outcome::Limited | Outcome::Full => {
                hub.metrics.visit(Visit::Limited);
                return;
            }
        }
        let waiting = match hub.web_dial(route, peer) {
            Ok(Ok(waiting)) => waiting,
            Ok(Err(DialRefusal::Offline | DialRefusal::Unauthorized)) => {
                hub.metrics.visit(Visit::Offline);
                return refuse(stream).await;
            }
            Ok(Err(DialRefusal::Busy)) => return hub.metrics.visit(Visit::Busy),
            Err(error) => {
                tracing::error!(error = ?error, "could not allocate a relay session id");
                hub.metrics.signals.fault(Fault::Random);
                return hub.metrics.visit(Visit::Busy);
            }
        };
        let accepted = match timeout(hub.limits.accept_timeout, waiting.accepted).await {
            Ok(Ok(accepted)) => accepted,
            Ok(Err(_)) => return hub.metrics.visit(Visit::Timeout),
            Err(_) => {
                hub.metrics.signals.timed_out(Stage::Accept);
                return hub.metrics.visit(Visit::Timeout);
            }
        };
        drop(waiting.pending);
        let Some(session) = hub.open(waiting.slot) else {
            hub.metrics.visit(Visit::Offline);
            return;
        };
        hub.metrics.visit(Visit::Spliced);
        hub.metrics.signals.session_ready(arrived.elapsed());
        let Accepted {
            peer: listener,
            permit,
            window,
        } = accepted;
        let _held = permit;
        splice(
            Peer::Tcp { stream, read },
            listener,
            session,
            [None, window],
        )
        .await;
    }
}

/// Reads until the ClientHello names its server, or shows it never will.
/// Returns what it read, which belongs to the session.
async fn read_hello(stream: &mut TcpStream) -> (Bytes, Hello) {
    let mut read = Vec::with_capacity(2048);
    loop {
        let hello = hello::read(&read);
        if hello != Hello::Need {
            return (Bytes::from(read), hello);
        }
        let room = MAX_HELLO.saturating_sub(read.len());
        if room == 0 {
            return (Bytes::from(read), Hello::NotTls);
        }
        let mut chunk = vec![0; room.min(4096)];
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return (Bytes::from(read), Hello::Need),
            Ok(count) => read.extend_from_slice(&chunk[..count]),
        }
    }
}

/// Tells the browser the name is unknown, then closes.
async fn refuse(mut stream: TcpStream) {
    let _ = timeout(Duration::from_secs(1), stream.write_all(&UNRECOGNIZED_NAME)).await;
    let _ = stream.shutdown().await;
}

/// Hands the connection to `fallback`, first saying who called.
async fn pass(hub: &Hub, mut stream: TcpStream, peer: SocketAddr, read: Bytes, fallback: &str) {
    let signals = &hub.metrics.signals;
    let mut upstream = match timeout(FALLBACK_TIMEOUT, TcpStream::connect(fallback)).await {
        Ok(Ok(upstream)) => upstream,
        Ok(Err(_)) => return signals.fault(Fault::WebFallback),
        Err(_) => return signals.timed_out(Stage::WebFallback),
    };
    let Ok(local) = stream.local_addr() else {
        return;
    };
    let mut header = proxy_header(peer, local);
    header.extend_from_slice(&read);
    if upstream.write_all(&header).await.is_err() {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream).await;
}

/// A PROXY protocol version 2 header for a TCP connection from `source`
/// to `destination`. Mixed families are both written as IPv6.
#[must_use]
pub fn proxy_header(source: SocketAddr, destination: SocketAddr) -> Vec<u8> {
    const SIGNATURE: &[u8; 12] = b"\r\n\r\n\0\r\nQUIT\n";
    let mut header = SIGNATURE.to_vec();
    header.push(0x21); // version 2, PROXY
    match (source.ip(), destination.ip()) {
        (IpAddr::V4(from), IpAddr::V4(to)) => {
            header.extend_from_slice(&[0x11, 0, 12]);
            header.extend_from_slice(&from.octets());
            header.extend_from_slice(&to.octets());
        }
        (from, to) => {
            let six = |ip: IpAddr| match ip {
                IpAddr::V4(ip) => ip.to_ipv6_mapped(),
                IpAddr::V6(ip) => ip,
            };
            header.extend_from_slice(&[0x21, 0, 36]);
            header.extend_from_slice(&six(from).octets());
            header.extend_from_slice(&six(to).octets());
        }
    }
    header.extend_from_slice(&source.port().to_be_bytes());
    header.extend_from_slice(&destination.port().to_be_bytes());
    header
}
