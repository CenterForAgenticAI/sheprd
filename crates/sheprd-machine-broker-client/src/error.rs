//! Typed errors for the machine broker protocol and client.

use crate::protocol::ErrorCode;
use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// How a broker starts its answer when it cannot decode a request because of
/// a name it does not know. What a request merely quotes comes after other words.
const UNKNOWN_VARIANT: &str = "invalid broker JSON: unknown variant `";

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
    /// `message` is the broker's own, for logs.
    #[error(
        "the machine broker that is running is older than this program and cannot do this. Update the app that runs it, Sheprd or Sheprd VM, then restart the broker"
    )]
    UnknownRequest { message: String },
    #[error("machine broker local sockets are only supported on Unix")]
    Unsupported,
    #[error("machine broker socket at {} is owned by another user", path.display())]
    UntrustedPeer { path: PathBuf },
    // keep-sorted end
}

impl Error {
    /// Reads a refusal from the wire.
    ///
    /// Brokers have no code of their own for a request they do not know, and
    /// those that need telling apart are out already. The name may also be a
    /// value inside a request they do know. That means the same: requests are
    /// written from this crate's types, so the name exists here and the broker
    /// is from before it.
    pub(crate) fn refused(code: ErrorCode, message: String) -> Self {
        if code == ErrorCode::InvalidRequest && message.starts_with(UNKNOWN_VARIANT) {
            Self::UnknownRequest { message }
        } else {
            Self::Broker { code, message }
        }
    }

    /// Returns the typed broker refusal code when this failure came from the
    /// broker itself.
    pub fn broker_code(&self) -> Option<ErrorCode> {
        match self {
            Self::Broker { code, .. } => Some(*code),
            Self::UnknownRequest { .. } => Some(ErrorCode::InvalidRequest),
            _ => None,
        }
    }

    /// Whether the broker preempted this client's lease (for example, because a
    /// human took over the machine).
    pub fn is_preempted(&self) -> bool {
        self.broker_code() == Some(ErrorCode::Preempted)
    }

    /// Whether the broker is from before the request, or a value in it,
    /// existed. It hangs up after such a request, so the connection is of no
    /// more use.
    pub fn is_unknown_request(&self) -> bool {
        matches!(self, Self::UnknownRequest { .. })
    }

    /// Whether a person is using the machine for now, and the lease still
    /// stands.
    pub fn is_paused(&self) -> bool {
        self.broker_code() == Some(ErrorCode::Paused)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;
