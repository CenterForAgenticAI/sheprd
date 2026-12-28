/// Why listening on a relay, or serving a session through one, failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("could not keep the relay keys")]
    Auth(#[from] crate::auth::Error),
    #[error(transparent)]
    Client(#[from] sheprd_relay::client::Error),
    #[error("could not send a shared app to an install link's fetch")]
    Install(#[source] std::io::Error),
    #[error("could not lock the relay keys")]
    KeyLock(#[source] super::shared::Error),
    #[error("could not read a relay key")]
    KeyRead(#[source] std::io::Error),
    /// Listening over the relay's WebSocket API, used when QUIC cannot
    /// get through, failed.
    #[error("could not listen on the relay over a WebSocket: {0}")]
    Socket(#[source] sheprd_relay::client_ws::Unreachable),
    #[error("a desktop's SSH session failed")]
    Ssh(#[source] std::io::Error),
    /// Nothing answered on the SSH port here: Remote Login is off, or a
    /// policy turned it off.
    #[error("the SSH server on this computer did not answer")]
    SshServer(#[source] std::io::Error),
    #[error("a stored relay key is not one")]
    StoredKey,
    #[error("the end-to-end tunnel failed")]
    Tunnel(#[from] sheprd_tunnel::Error),
    #[error("could not take a webhook a relay handed over")]
    Webhook(#[source] std::io::Error),
    // keep-sorted end
}

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;
