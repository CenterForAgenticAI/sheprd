//! Demo mode: `error-demo.ftl`.

use super::Localize;
use crate::{demo::Error, i18n::fl};

impl Localize for Error {
    fn localize(&self) -> String {
        match self {
            // keep-sorted start
            Self::AlreadyRunning(path) => {
                fl!(
                    "error-demo-already-running",
                    path = path.display().to_string()
                )
            }
            Self::Core(error) => fl!("error-demo-core", error = error.to_string()),
            Self::Declined => fl!("error-demo-declined"),
            Self::Exited { status, log } => fl!(
                "error-demo-exited",
                status = status.clone(),
                log = log.display().to_string()
            ),
            Self::Io(error) => fl!("error-demo-io", error = error.to_string()),
            Self::NoDaemon => fl!("error-demo-no-daemon"),
            Self::NoPhone => fl!("error-demo-no-phone"),
            Self::NoState => fl!("error-demo-no-state"),
            Self::NotClaimed => fl!("error-demo-not-claimed"),
            Self::NotRunning => fl!("error-demo-not-running"),
            Self::Pair(error) => fl!("error-demo-pair", error = error.to_string()),
            Self::Profile(path) => fl!("error-demo-profile", path = path.display().to_string()),
            Self::Quit(error) => fl!("error-demo-quit", error = error.to_string()),
            Self::StartTimeout(log) => {
                fl!("error-demo-start-timeout", log = log.display().to_string())
            }
            Self::Unsupported => fl!("error-demo-unsupported"),
            // keep-sorted end
        }
    }
}
