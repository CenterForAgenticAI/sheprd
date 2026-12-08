//! Launch at login's failures on Windows and Linux, from
//! `error-launch-at-login.ftl`.

use super::Localize;
use crate::{i18n::fl, launch_at_login::Error};

impl Localize for Error {
    fn localize(&self) -> String {
        match self {
            #[cfg(windows)]
            Self::NoLauncher { path } => fl!(
                "error-launch-at-login-no-launcher",
                path = path.display().to_string()
            ),
            Self::CurrentExe(_) => fl!("error-launch-at-login-current-exe"),
            #[cfg(windows)]
            Self::Registry { operation, .. } => {
                fl!("error-launch-at-login-registry", operation = *operation)
            }
            #[cfg(target_os = "linux")]
            Self::ConfigRoot(error) => error.localize(),
            #[cfg(target_os = "linux")]
            Self::InvalidExecutablePath { path } => fl!(
                "error-launch-at-login-invalid-executable-path",
                path = path.display().to_string()
            ),
            #[cfg(target_os = "linux")]
            Self::UnsafePath { path } => fl!(
                "error-launch-at-login-unsafe-path",
                path = path.display().to_string()
            ),
            #[cfg(target_os = "linux")]
            Self::AutostartDir { path, .. } => fl!(
                "error-launch-at-login-autostart-dir",
                path = path.display().to_string()
            ),
            #[cfg(target_os = "linux")]
            Self::Autostart {
                operation, path, ..
            } => fl!(
                "error-launch-at-login-autostart",
                operation = *operation,
                path = path.display().to_string()
            ),
        }
    }
}
