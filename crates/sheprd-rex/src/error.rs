//! Typed errors for the `sheprd-rex` adapter.

use std::io;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Backend(#[from] sheprd_backend::Error),
    #[error("rex connection closed")]
    Closed,
    #[error("invalid rex endpoint: {0}")]
    Endpoint(String),
    #[error(
        "refusing unencrypted non-loopback rex endpoint `{0}`; use an SSH tunnel or explicitly opt into plaintext TCP"
    )]
    InsecureRemote(String),
    #[error("invalid rex terminal address")]
    InvalidAddress,
    #[error("rex i/o: {0}")]
    Io(#[from] io::Error),
    #[error("rex json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("rex protocol error: {0}")]
    Protocol(String),
    #[error("rex server error ({code}): {message}")]
    Server { code: String, message: String },
    #[error(transparent)]
    Session(#[from] sheprd_session::panes::Error),
    #[error(transparent)]
    Terminal(#[from] sheprd_terminal::Error),
    #[error("rex request timed out")]
    Timeout,
    #[error("refusing rex socket `{0}`: not owned by current user")]
    UntrustedSocket(String),
    #[error("rex websocket: {0}")]
    WebSocket(#[from] Box<tungstenite::Error>),
}

impl From<tungstenite::Error> for Error {
    fn from(error: tungstenite::Error) -> Self {
        Self::WebSocket(Box::new(error))
    }
}
