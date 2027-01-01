//! Typed errors for the machine broker protocol and client.

use crate::protocol::ErrorCode;
use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What to tell someone whose broker does not know a request.
pub const OUTDATED_BROKER: &str = "the machine broker that is running is older than this program and cannot do this. Update the app that runs it, Sheprd or Sheprd VM, then restart the broker";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("guest agent error: {0}")]
    Agent(#[from] sheprd_machine_protocol::Error),
    #[error("{code}: {message}")]
    Broker { code: ErrorCode, message: String },
    #[error("{0}")]
    InvalidLog(String),
    #[error("invalid broker owner: {0}")]
    InvalidOwner(&'static str),
    #[error("broker I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid broker JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cannot determine Sheprd state directory (HOME is not set)")]
    NoStateDir,
    #[error("unexpected broker reply: {0}")]
    Protocol(&'static str),
    #[error("broker frame of {size} bytes exceeds the {limit}-byte limit")]
    TooLarge { size: usize, limit: usize },
    #[error("machine broker unavailable at {}: {source}", path.display())]
    Unavailable {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("machine broker local sockets are only supported on Unix")]
    Unsupported,
    #[error("machine broker socket at {} is owned by another user", path.display())]
    UntrustedPeer { path: PathBuf },
    // keep-sorted end
}

impl Error {
    /// Returns the typed broker refusal code when this failure came from the
    /// broker itself.
    pub fn broker_code(&self) -> Option<ErrorCode> {
        match self {
            Self::Broker { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Whether the broker preempted this client's lease (for example, because a
    /// human took over the machine).
    pub fn is_preempted(&self) -> bool {
        self.broker_code() == Some(ErrorCode::Preempted)
    }

    /// Whether the broker is from before the request existed. It hangs up after
    /// such a request, so the connection is of no more use.
    pub fn is_unknown_request(&self) -> bool {
        // Brokers have no code of their own for this, and those that need
        // telling apart are out already.
        matches!(
            self,
            Self::Broker { code: ErrorCode::InvalidRequest, message }
                if message.contains("unknown variant")
        )
    }

    /// Whether a person is using the machine for now, and the lease still
    /// stands.
    pub fn is_paused(&self) -> bool {
        self.broker_code() == Some(ErrorCode::Paused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_request_the_broker_does_not_know_makes_it_older() {
        let broker = |code, message: &str| Error::Broker {
            code,
            message: message.into(),
        };
        let unknown = "invalid broker JSON: unknown variant `log_write`, expected `hello`";
        assert!(broker(ErrorCode::InvalidRequest, unknown).is_unknown_request());
        assert!(!broker(ErrorCode::InvalidRequest, "host is required").is_unknown_request());
        assert!(!broker(ErrorCode::NotFound, unknown).is_unknown_request());
        assert!(!Error::Unsupported.is_unknown_request());
    }
}
