//! Blocking MCP client primitives shared by reviews and the host gateway.
mod challenge;
mod credential;
mod destination;
pub mod http;
pub mod oauth;
mod owner;
pub use credential::{Client, ClientAuth, SavedCredential, Source};
pub use owner::{Owner, SHEPRD};
use url::{Host, Url};
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid MCP endpoint")]
    InvalidApiUrl,
    #[error(
        "sign-in stopped: this server uses plain HTTP but sends you to another address to sign in; use HTTPS or a token"
    )]
    ForeignSignIn,
    #[error("sign in again")]
    Authentication,
    #[error("sign-in cancelled")]
    Cancelled,
    #[error("OAuth sign-in failed: {0}")]
    OAuth(String),
    /// The server registers no apps on its own, or refused to.
    #[error("this server needs an OAuth app of your own; enter its client ID")]
    ClientIdRequired,
    #[error(
        "invalid callback address: use http://127.0.0.1:PORT/PATH or http://localhost:PORT/PATH"
    )]
    InvalidCallback,
    #[error("port {0} is in use, so the sign-in cannot return to Sheprd; free it and retry")]
    CallbackBusy(u16),
    /// Discovery now names another token endpoint than the one the person
    /// confirmed for the client secret.
    #[error(
        "this server now signs in at another address; check it, then enter the client secret again"
    )]
    SignInMoved,
    /// Discovery chose where the client secret goes, and nobody agreed yet.
    #[error("confirm in Settings > MCP where this server may send the client secret")]
    SecretUnconfirmed,
    #[error("token rejected (HTTP {0})")]
    TokenRejected(u16),
    #[error("OAuth sign-in timed out")]
    OAuthTimeout,
    #[error("invalid JSON response")]
    Json(#[from] serde_json::Error),
    #[error("cannot read response")]
    Read(#[source] std::io::Error),
    #[error("response too large")]
    Size,
    #[error("HTTP {0}")]
    Status(u16),
    /// The token is valid but lacks these space separated scopes. Empty when
    /// the server named none.
    #[error("this sign-in lacks a permission the server needs; sign in again")]
    InsufficientScope(String),
    #[error("MCP request failed")]
    Transport(#[source] Box<ureq::Error>),
    #[error("invalid MCP response")]
    InvalidResponse,
}
impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        // These quote a URL or header, either of which can hold a secret.
        Self::Transport(Box::new(match e {
            ureq::Error::BadUri(_) => ureq::Error::BadUri("invalid address".into()),
            ureq::Error::ConnectProxyFailed(_) => ureq::Error::ConnectProxyFailed("refused".into()),
            ureq::Error::RequireHttpsOnly(_) => {
                ureq::Error::RequireHttpsOnly("invalid address".into())
            }
            ureq::Error::Protocol(_) => ureq::Error::ConnectionFailed,
            e => e,
        }))
    }
}
/// Accepts HTTPS, and HTTP on loopback only.
pub fn validate_api_url(raw: &str) -> Result<String> {
    validate(raw, |url| {
        matches!(
            url.host_str(),
            Some("localhost" | "127.0.0.1" | "::1" | "[::1]")
        )
    })
}
/// Also accepts HTTP to a host on the local network, for a server the person
/// configured. Never use it alone on a URL learned from a server.
pub fn validate_server_url(raw: &str) -> Result<String> {
    validate(raw, local_host)
}
/// Like [`validate_server_url`], for the MCP endpoint itself: servers may
/// take options in its query. Secret parameters are kept apart from the URL.
pub fn validate_mcp_url(raw: &str) -> Result<String> {
    let mut url = Url::parse(raw.trim()).map_err(|_| Error::InvalidApiUrl)?;
    let query = url.query().map(str::to_owned);
    url.set_query(None);
    let base = validate_server_url(url.as_str())?;
    Ok(match query {
        Some(query) if !query.is_empty() => format!("{base}?{query}"),
        _ => base,
    })
}
fn local_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => local_ip(ip.into()),
        Some(Host::Ipv6(ip)) => local_ip(ip.into()),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            !name.is_empty()
                && (!name.contains('.')
                    || [".local", ".lan", ".internal", ".home.arpa"]
                        .iter()
                        .any(|suffix| name.ends_with(suffix)))
        }
        None => false,
    }
}
fn local_ip(ip: std::net::IpAddr) -> bool {
    !ip.is_unspecified() && !ip.is_multicast() && !sheprd_relay::endpoint::public(ip)
}
fn validate(raw: &str, allow_http: impl Fn(&Url) -> bool) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let url = Url::parse(trimmed).map_err(|_| Error::InvalidApiUrl)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::InvalidApiUrl);
    }
    match url.scheme() {
        "https" if url.has_host() => {}
        "http" if allow_http(&url) => {}
        _ => return Err(Error::InvalidApiUrl),
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}
