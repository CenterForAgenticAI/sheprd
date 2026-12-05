//! Why a demo could not start, be found, or be stopped.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("Could not run the demo's made-up core: {0}")]
    Core(#[from] sheprd_demo::Error),
    #[error("Could not set up the demo profile: {0}")]
    Io(#[from] std::io::Error),
    #[error("No state directory: set HOME or XDG_STATE_HOME")]
    NoState,
    #[error("No demo is running")]
    NotRunning,
    #[error("{} is not a demo profile Sheprd made", .0.display())]
    Profile(PathBuf),
    #[error("The demo could not be asked to quit: {0}")]
    Quit(#[source] sheprd_control_protocol::Error),
    #[error("The demo is not available on this platform yet")]
    Unsupported,
    // keep-sorted end
}
