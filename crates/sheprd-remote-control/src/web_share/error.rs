/// Why the web share could not get or serve its certificate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("the ACME CA refused or failed")]
    Acme(#[source] instant_acme::Error),
    #[error("the ACME CA did not validate the share: {0}")]
    Authorization(String),
    #[error("the certificate or its key does not parse")]
    Certificate,
    #[error("the ACME CA gave a DNS-01 value that is not a SHA-256 digest")]
    ChallengeValue,
    #[error("the web share's state did not encode")]
    Json(#[source] serde_json::Error),
    #[error("the ACME CA offered no DNS-01 challenge")]
    NoDnsChallenge,
    #[error(
        "webhooks are on but there is no home directory to find the automation daemon's socket in; pass --hooks-socket"
    )]
    NoHooksSocket,
    #[error("no randomness for the share label")]
    Random(#[source] getrandom::Error),
    #[error(transparent)]
    Relay(#[from] sheprd_relay::client::Error),
    #[error("the relay listener stopped")]
    Stopped,
    #[error("could not keep the web share's files")]
    Store(#[from] crate::auth::Error),
    #[error("the TLS configuration could not be built")]
    Tls(#[source] rustls::Error),
    #[error("the relay names a web zone that is not a DNS zone")]
    Zone,
    // keep-sorted end
}

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;
