//! Blocking MCP client primitives shared by reviews and the host gateway.
mod credential;
mod destination;
pub mod http;
pub mod oauth;
pub use credential::{SavedCredential, Source};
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
    #[error("OAuth discovery or authorization failed")]
    OAuth(String),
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
    #[error("MCP request failed")]
    Transport(#[source] Box<ureq::Error>),
    #[error("invalid MCP response")]
    InvalidResponse,
}
impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        Self::Transport(Box::new(e))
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
