//! Why a demo could not start, be found, or be stopped.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("A demo is already running in {}", .0.display())]
    AlreadyRunning(PathBuf),
    #[error("Could not run the demo's made-up core: {0}")]
    Core(#[from] sheprd_demo::Error),
    #[error("The phone was not approved")]
    Declined,
    #[error("The demo app quit as it started ({status}); see {}", log.display())]
    Exited { status: String, log: PathBuf },
    #[error("Could not set up the demo profile: {0}")]
    Io(#[from] std::io::Error),
    #[error("The remote control daemon is not beside Sheprd, so no phone can see the demo")]
    NoDaemon,
    #[error("No running demo shows on phones; start one with sheprd demo start --phone")]
    NoPhone,
    #[error("No state directory: set HOME or XDG_STATE_HOME")]
    NoState,
    #[error("No phone claimed the pairing link in time")]
    NotClaimed,
    #[error("No demo is running")]
    NotRunning,
    #[error("The demo's phone daemon refused: {0}")]
    Pair(#[source] sheprd_remote_control::control::Error),
    #[error("{} is not a demo profile Sheprd made", .0.display())]
    Profile(PathBuf),
    #[error("The demo could not be asked to quit: {0}")]
    Quit(#[source] sheprd_control_protocol::Error),
    #[error("The demo app did not answer in time; see {}", .0.display())]
    StartTimeout(PathBuf),
    #[error("The demo is not available on this platform yet")]
    Unsupported,
    // keep-sorted end
}
