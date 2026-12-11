//! Typed errors returned by `sheprd-greptile`. Secret values never appear in
//! display messages or debug output.

use chrono::{DateTime, Utc};
use thiserror::Error;

/// Result alias using this crate's root [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Greptile rejected the credentials; sign in again")]
    Authentication,
    #[error("Greptile request cancelled")]
    Cancelled,
    #[error("the Greptile sign-in changed during the request; try again")]
    CredentialChanged,
    #[error("Greptile credential store: {0}")]
    Credentials(#[from] sheprd_credentials::Error),
    #[error("Greptile denied access to this resource")]
    Forbidden,
    #[error(
        "the Greptile sign-in lacks a needed permission; sign in again in Settings > Providers"
    )]
    InsufficientScope,
    #[error("invalid Greptile API URL")]
    InvalidApiUrl,
    #[error("invalid Greptile API key or credential record")]
    InvalidCredential,
    #[error("invalid Greptile pull request target: {0}")]
    InvalidTarget(String),
    #[error("Greptile MCP tool error ({code}): {message}")]
    Mcp { code: i64, message: String },
    #[error("no Greptile sign-in is configured")]
    NotSignedIn,
    #[error("Greptile OAuth flow failed: {0}")]
    OAuth(String),
    #[error("Greptile OAuth sign-in timed out")]
    OAuthTimeout,
    #[error("Greptile response could not be parsed as JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Greptile rate limit reached")]
    RateLimit { reset: Option<DateTime<Utc>> },
    #[error("failed to read Greptile response: {0}")]
    Read(#[source] std::io::Error),
    #[error("Greptile response exceeded the size limit")]
    Size,
    #[error("Greptile returned HTTP {0}")]
    Status(u16),
    #[error("select a Greptile organization in Settings > Providers")]
    TenantRequired,
    #[error("Greptile request failed: {0}")]
    Transport(Box<ureq::Error>),
}

impl From<ureq::Error> for Error {
    fn from(error: ureq::Error) -> Self {
        Self::Transport(Box::new(error))
    }
}
