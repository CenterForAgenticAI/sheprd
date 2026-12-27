//! Reaching a relay by its endpoint: its `/v1/info` over HTTPS for the
//! QUIC port and certificate pin, every address its name resolves to, and
//! a QUIC connection to the first that answers. Shared by everything that
//! listens on or dials a relay, so each tries addresses the same way.

use super::{Error, Result, connect};
use crate::{
    Endpoint,
    endpoint::{Info, QuicInfo},
    pin::Pin,
};
use quinn::Connection;
use std::{
    future::Future,
    net::SocketAddr,
    sync::{Mutex, PoisonError},
    time::Duration,
};

/// How long reading `/v1/info` may take.
const INFO_TIMEOUT: Duration = Duration::from_secs(10);
/// The most of `/v1/info` read; it is a few hundred bytes.
const INFO_LIMIT: u64 = 16 * 1024;
/// How long one of a relay's addresses may take to answer before the next
/// is tried. The last is given QUIC's own handshake time.
const ATTEMPT: Duration = Duration::from_secs(5);
/// How many of a relay's addresses are tried per connection.
const MAX_ADDRESSES: usize = 8;

/// Connects to the relay at `endpoint` over QUIC, at the first of its
/// addresses that answers, trusting the certificate `/v1/info` names.
pub async fn reach(endpoint: &Endpoint) -> Result<Connection> {
    reach_pinned(endpoint, None).await
}

/// [`reach`], but when `expected` holds a pin, such as the one Sheprd's
/// signed relay list carries, only a certificate with that pin is
/// trusted: a `/v1/info` naming another, which a TLS-inspecting proxy or a
/// mis-issued certificate could forge, fails with [`Error::PinMismatch`]
/// and nothing is dialed.
pub async fn reach_pinned(endpoint: &Endpoint, expected: Option<Pin>) -> Result<Connection> {
    Ok(connect_endpoint(endpoint, expected, false).await?.0)
}

/// [`reach_pinned`], for a listener: refuses locally with
/// [`Error::ListenTokenRequired`] when `/v1/info` says the relay requires a
/// listen token and `has_token` is false, avoiding QUIC connects and ban
/// strikes on the relay without conflating an unverified HTTPS response with
/// an authenticated [`crate::wire::Status::Forbidden`] from the pinned QUIC
/// server.
pub async fn reach_listen(
    endpoint: &Endpoint,
    expected: Option<Pin>,
    has_token: bool,
) -> Result<Connection> {
    Ok(reach_listen_info(endpoint, expected, has_token).await?.0)
}

/// [`reach_listen`], with what the relay said of itself in `/v1/info`,
/// such as whether it serves install links ([`Info::install_links`]).
pub async fn reach_listen_info(
    endpoint: &Endpoint,
    expected: Option<Pin>,
    has_token: bool,
) -> Result<(Connection, Info)> {
    let (addresses, reported, info) = quic(endpoint, false).await?;
    let pin = trusted(reported, expected)?;
    check_listen_token(&info, has_token)?;
    let connection = first_reachable(&addresses, ATTEMPT, |address| connect(address, pin)).await?;
    Ok((connection, info))
}

/// How [`reach_listen_or_socket`] found a relay can be listened on.
#[derive(Debug)]
pub enum Reached {
    /// Over this QUIC connection.
    Quic(Connection, Info),
    /// Only over its WebSocket API (`client_ws`): QUIC did not get through.
    Socket(Info),
}

/// [`reach_listen_info`], for a listener that can also use the relay's
/// WebSocket API: says so when the relay offers it and QUIC cannot get
/// through, as on a network that blocks UDP. Each address has [`ATTEMPT`]
/// to answer.
///
/// A relay that is reached but not trusted, or that refuses, still fails:
/// only silence, no UDP socket, or a relay without QUIC falls back. With
/// `expected`, a relay must still name that pin in `/v1/info`, and a
/// listener with a token never falls back: a WebSocket cannot check the
/// pin, which is what protects the token. Over plain `http`, which only a
/// local address may use, a WebSocket protects nothing: neither a token nor
/// a relay with a pin goes over one.
pub async fn reach_listen_or_socket(
    endpoint: &Endpoint,
    expected: Option<Pin>,
    has_token: bool,
) -> Result<Reached> {
    let info = fetch_info(endpoint).await?;
    check_listen_token(&info, has_token)?;
    let socket =
        info.websocket && socket_will_do(endpoint.is_secure(), expected.is_some(), has_token);
    let Some(quic) = &info.quic else {
        return if socket && expected.is_none() {
            Ok(Reached::Socket(info))
        } else {
            Err(Error::NoQuic)
        };
    };
    let pin = trusted(pin(quic)?, expected)?;
    let addresses = addresses(endpoint, quic.port).await?;
    let reached = reach_unless_blocked(&addresses, |address| async move {
        tokio::time::timeout(ATTEMPT, connect(address, pin))
            .await
            .unwrap_or(Err(Error::Connection(quinn::ConnectionError::TimedOut)))
    })
    .await;
    match reached {
        Ok(connection) => Ok(Reached::Quic(connection, info)),
        Err(error) if blocked(&error) && socket => Ok(Reached::Socket(info)),
        Err(error) => Err(error),
    }
}

/// [`first_reachable`], but what an address answered is reported over
/// another's silence: a relay that is there and not trusted, or refuses,
/// must not look like a network that carries no UDP.
async fn reach_unless_blocked<C, F>(
    addresses: &[SocketAddr],
    mut connect: impl FnMut(SocketAddr) -> F,
) -> Result<C>
where
    F: Future<Output = Result<C>>,
{
    let answer = Mutex::new(None);
    let reached = first_reachable(addresses, ATTEMPT, |address| {
        let connecting = connect(address);
        let answer = &answer;
        async move {
            let tried = connecting.await;
            match tried {
                Err(error) if answered(&error) => {
                    let silence = Error::Connection(quinn::ConnectionError::TimedOut);
                    *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
                    Err(silence)
                }
                tried => tried,
            }
        }
    })
    .await;
    let answer = answer.into_inner().unwrap_or_else(PoisonError::into_inner);
    match (reached, answer) {
        (Err(_), Some(answer)) => Err(answer),
        (reached, _) => reached,
    }
}

/// Whether `error` came from the other side, or from what it sent.
fn answered(error: &Error) -> bool {
    matches!(error, Error::Connection(error) if *error != quinn::ConnectionError::TimedOut)
}

/// Whether a WebSocket protects enough to stand in for QUIC. A pinned
/// relay's token needs the pin, which only QUIC checks; a token or a pin
/// alone needs at least TLS.
const fn socket_will_do(secure: bool, pinned: bool, has_token: bool) -> bool {
    match (pinned, has_token) {
        (true, true) => false,
        (true, false) | (false, true) => secure,
        (false, false) => true,
    }
}

/// Whether `error` is what a network that carries no UDP looks like,
/// rather than an answer from the relay.
fn blocked(error: &Error) -> bool {
    matches!(
        error,
        Error::Bind(_) | Error::Connection(quinn::ConnectionError::TimedOut)
    )
}

/// Refuses before dialing QUIC when `/v1/info` reports that the relay requires
/// a listen token and this caller has none.
fn check_listen_token(info: &Info, has_token: bool) -> Result<()> {
    if info.listen_token && !has_token {
        return Err(Error::ListenTokenRequired);
    }
    Ok(())
}

/// Connect an owner only when the selected HTTPS relay also hosts the browser
/// guest, with what the relay said of itself: whether it holds sealed
/// invitations ([`Info::invitations`]), so the owner's link can be short,
/// link-preview cards ([`Info::cards`]), and static snapshots
/// ([`Info::static_share_max_secs`]).
pub async fn reach_share(endpoint: &Endpoint, expected: Option<Pin>) -> Result<(Connection, Info)> {
    connect_endpoint(endpoint, expected, true).await
}

/// [`reach_pinned`], and what the relay's `/v1/info` said, read once: a
/// listener learns there whether the relay offers web shares
/// ([`Info::web`]) before it sends anything about them.
pub async fn reach_with_info(
    endpoint: &Endpoint,
    expected: Option<Pin>,
) -> Result<(Connection, Info)> {
    let (addresses, reported, info) = quic(endpoint, false).await?;
    let pin = trusted(reported, expected)?;
    let connection = first_reachable(&addresses, ATTEMPT, |address| connect(address, pin)).await?;
    Ok((connection, info))
}

/// Reads a relay's `/v1/info` without opening a QUIC connection.
pub async fn fetch_info(endpoint: &Endpoint) -> Result<Info> {
    let url = endpoint.info().to_string();
    tokio::task::spawn_blocking(move || info(&url))
        .await
        .map_err(|_| Error::InfoFormat)?
}
async fn connect_endpoint(
    endpoint: &Endpoint,
    expected: Option<Pin>,
    require_viewer: bool,
) -> Result<(Connection, Info)> {
    let (addresses, reported, info) = quic(endpoint, require_viewer).await?;
    let pin = trusted(reported, expected)?;
    let connection = first_reachable(&addresses, ATTEMPT, |address| connect(address, pin)).await?;
    Ok((connection, info))
}

/// The pin to dial with: the one expected when there is one, which the
/// relay must also report.
fn trusted(reported: Pin, expected: Option<Pin>) -> Result<Pin> {
    match expected {
        Some(expected) if expected != reported => Err(Error::PinMismatch),
        _ => Ok(reported),
    }
}

/// Connects to the first of `addresses` that answers, in the resolver's
/// order: a relay with IPv6 and IPv4 records is still reached from a
/// network with a route to only one of them. An address that fails, or
/// takes longer than `attempt` while another is left, gives way to the
/// next; the last one's failure is the one reported.
pub async fn first_reachable<C, F>(
    addresses: &[SocketAddr],
    attempt: Duration,
    mut connect: impl FnMut(SocketAddr) -> F,
) -> Result<C>
where
    F: Future<Output = Result<C>>,
{
    let (last, earlier) = addresses
        .split_last()
        .ok_or_else(|| Error::Resolve(std::io::Error::other("no address")))?;
    for address in earlier {
        if let Ok(Ok(connection)) = tokio::time::timeout(attempt, connect(*address)).await {
            return Ok(connection);
        }
    }
    connect(*last).await
}

/// Where the relay's QUIC listens (every address its name resolves to, up
/// to [`MAX_ADDRESSES`]), its certificate's pin, and the rest of its
/// `/v1/info`.
async fn quic(endpoint: &Endpoint, require_viewer: bool) -> Result<(Vec<SocketAddr>, Pin, Info)> {
    let url = endpoint.info().to_string();
    let info = tokio::task::spawn_blocking(move || info(&url))
        .await
        .map_err(|_| Error::InfoFormat)??;
    if require_viewer && !(info.websocket && info.share_viewer) {
        return Err(Error::NoShareViewer);
    }
    let quic = info.quic.clone().ok_or(Error::NoQuic)?;
    let pin = pin(&quic)?;
    let addresses = addresses(endpoint, quic.port).await?;
    Ok((addresses, pin, info))
}

/// Every address the relay's name resolves to, up to [`MAX_ADDRESSES`].
async fn addresses(endpoint: &Endpoint, port: u16) -> Result<Vec<SocketAddr>> {
    let host = endpoint.hostname();
    Ok(tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(Error::Resolve)?
        .take(MAX_ADDRESSES)
        .collect())
}

/// Reads `/v1/info` at `url`. Blocking.
fn info(url: &str) -> Result<Info> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(INFO_TIMEOUT))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(Box::new)?;
    let status = response.status();
    let headers = response.headers();
    if status.as_u16() == 403
        && crate::endpoint::is_ban(|name| headers.get(name).and_then(|value| value.to_str().ok()))
    {
        let header = |name| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
        };
        return Err(Error::Banned(crate::ban::Ban::from_parts(
            header(crate::ban::REASON_HEADER),
            header(crate::ban::SECONDS_HEADER),
        )));
    }
    if !status.is_success() {
        return Err(Error::Info(Box::new(ureq::Error::StatusCode(
            status.as_u16(),
        ))));
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(INFO_LIMIT)
        .read_to_vec()
        .map_err(Box::new)?;
    serde_json::from_slice(&body).map_err(|_| Error::InfoFormat)
}

fn pin(quic: &QuicInfo) -> Result<Pin> {
    crate::endpoint::decode_pin(&quic.pin).ok_or(Error::InfoFormat)
}

#[cfg(test)]
mod tests;
