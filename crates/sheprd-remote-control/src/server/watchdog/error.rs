/// Which internal health check failed repeatedly before the daemon exited
/// for its service manager to restart it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("remote control self-check failed: control endpoint did not answer")]
    Control,
    #[error("remote control self-check failed: HTTPS listener stopped")]
    HttpsListener,
    #[error("remote control self-check failed: async runtime stalled")]
    Runtime,
    // keep-sorted end
}
