//! Why a device's agent rows could not be read.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("The host's agent rows are not ones this app can read")]
    Answer(#[source] serde_json::Error),
    #[error(transparent)]
    Daemon(#[from] sheprd_remote_control::app::Error),
    #[error("Could not run sheprd-remote-control on the host")]
    Run(#[source] sheprd_client::Error),
    #[error("Agent rows cannot be read from this kind of device")]
    Unsupported,
    // keep-sorted end
}
