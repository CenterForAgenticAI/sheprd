use crate::{Method, frame, hello};
use std::{io, path::PathBuf, process::ExitStatus};

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("the agent was still working when the wait ended")]
    AgentBusy,
    #[error("the agent ended{}", .code.map(|code| format!(" with code {code}")).unwrap_or_default())]
    AgentExited { code: Option<i32> },
    /// `status` is the agent's own word for how its turn ended.
    #[error("the agent reported {status} while working on its prompt")]
    AgentFailed { status: String },
    /// `status` is the agent's own word, such as `blocked`, when it gave one.
    #[error("{}", match .status.as_deref() {
        Some(status) => format!("the agent is {status}, not ready for its prompt; answer it in its terminal"),
        None => "the agent did not say it was ready; it may be waiting on a dialog, such as trusting its folder".to_owned(),
    })]
    AgentNotReady { status: Option<String> },
    #[error(transparent)]
    Backend(#[from] sheprd_backend::Error),
    #[error("too many herdr-core requests are waiting for an answer")]
    Busy,
    #[error(transparent)]
    ChatRecovery(#[from] crate::chat_recovery::Error),
    #[error(transparent)]
    Compat(#[from] hello::Mismatch),
    #[error("cannot reach herdr-core at {}", path.display())]
    Connect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Convert(#[from] sheprd_client::herdr::convert::Error),
    #[error("the step ran out of time")]
    Expired,
    #[error(transparent)]
    Frame(#[from] frame::Error),
    #[error("herdr-core sent an invalid {0} answer")]
    Invalid(Method, #[source] serde_json::Error),
    #[error("herdr-core I/O failed")]
    Io(#[from] io::Error),
    #[error("invalid herdr-core message")]
    Json(#[from] serde_json::Error),
    #[error("the connection to herdr-core was lost")]
    Lost,
    #[error("no home folder to find herdr-core in")]
    NoHome,
    #[error("herdr-core broke the protocol: {0}")]
    Protocol(#[from] Violation),
    /// `kind` and `message` are the core's own words, kept for diagnostics.
    #[error("herdr-core refused {method}: {message}")]
    Refused {
        method: Method,
        kind: Option<String>,
        message: String,
    },
    #[error("HC_SESSION {0:?} cannot be a folder name")]
    Session(String),
    #[error(transparent)]
    Sessions(#[from] crate::sessions::Error),
    #[error(transparent)]
    Spaces(#[from] sheprd_session::spaces::Error),
    #[error("cannot start herdr-core at {}", binary.display())]
    Start {
        binary: PathBuf,
        #[source]
        source: io::Error,
    },
    /// `stderr` is the start command's bounded output, for diagnostics.
    #[error("herdr-core did not start ({status})")]
    StartFailed { status: ExitStatus, stderr: String },
    #[error("herdr-core did not start within {0:?}")]
    StartTimeout(std::time::Duration),
    #[error("stopped on request")]
    Stopped,
    #[error(transparent)]
    Terminal(#[from] sheprd_terminal::Error),
    #[error("herdr-core did not answer {0} in time")]
    Timeout(Method),
    // keep-sorted end
}

/// How herdr-core words a refused `terminal.run` whose holder, the process
/// that owns the terminals, runs another build than the core: 0.1.22 says
/// "holder build … is not current for core build …", 0.1.13 "holder build …
/// differs from core build …". A core running during an update is the older.
const STALE_BUILD: [&str; 2] = ["is not current for core build", "differs from core build"];

impl Error {
    /// Whether the core cannot start terminals because its executable was
    /// replaced while it ran, as a rebuild or an in-place update does: the
    /// holder it starts from that path is another build, which it refuses
    /// until `herdr-core server restart`. Running programs survive that.
    pub fn stale_core(&self) -> bool {
        matches!(
            self,
            Self::Refused { method: Method::TerminalRun, kind: Some(kind), message }
                if kind == crate::wire::UNAVAILABLE
                    && message.contains("holder build")
                    && STALE_BUILD.iter().any(|words| message.contains(words))
        )
    }
}

/// How the core broke the protocol; the connection ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Violation {
    // keep-sorted start
    #[error("a hello reply longer than {0} bytes")]
    LongHello(usize),
    #[error("an event line longer than {0} bytes")]
    LongLine(usize),
    #[error("a stream sent past its credit")]
    PastCredit,
    #[error("the hello reply was not framed")]
    Unframed,
    // keep-sorted end
}
