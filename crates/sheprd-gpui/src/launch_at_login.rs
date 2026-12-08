//! **Launch at login** on Windows and Linux.
//!
//! - On Windows, the current user's `Run` registry key (`Herdr UI` pointing at
//!   `sheprd-launcher.exe`) is the setting, with `StartupApproved\Run` checked
//!   so Task Manager / Startup apps marks stay respected.
//! - On Linux, the freedesktop XDG Autostart desktop entry
//!   (`$XDG_CONFIG_HOME/autostart/org.sheprd.Sheprd.desktop`, falling back to
//!   `~/.config/autostart/org.sheprd.Sheprd.desktop`) is the setting.
//!
//! Nothing is kept in the config file on either platform, so external changes
//! or uninstalls are reflected directly. macOS has no such setting yet.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(windows)]
    #[error(
        "Launch at login needs {} beside the app, at {}",
        windows::LAUNCHER,
        path.display()
    )]
    NoLauncher { path: PathBuf },
    #[error("Could not find the running executable")]
    CurrentExe(#[source] std::io::Error),
    #[cfg(windows)]
    #[error("Could not {operation} the startup entry")]
    Registry {
        operation: &'static str,
        #[source]
        source: windows_result::Error,
    },
    #[cfg(target_os = "linux")]
    #[error(transparent)]
    ConfigRoot(#[from] sheprd_client::local_path::PathError),
    #[cfg(target_os = "linux")]
    #[error("Launch at login cannot write executable path {}", path.display())]
    InvalidExecutablePath { path: PathBuf },
    #[cfg(target_os = "linux")]
    #[error("Refusing to use symlink or non-regular autostart path {}", path.display())]
    UnsafePath { path: PathBuf },
    #[cfg(target_os = "linux")]
    #[error("Could not create the autostart directory {}", path.display())]
    AutostartDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[cfg(target_os = "linux")]
    #[error("Could not {operation} the autostart entry at {}", path.display())]
    Autostart {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// What the startup entry looks like now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Off,
    On,
    /// Present, but turned off in Startup apps; Windows skips it at sign-in.
    #[cfg(windows)]
    DisabledByWindows,
}

/// Reads the current launch-at-login state off the UI thread.
pub(crate) fn state() -> Result<State, Error> {
    #[cfg(windows)]
    {
        windows::state()
    }
    #[cfg(target_os = "linux")]
    {
        linux::state()
    }
}

/// Enables or disables launch at login off the UI thread.
pub(crate) fn set(enabled: bool) -> Result<(), Error> {
    #[cfg(windows)]
    {
        windows::set(enabled)
    }
    #[cfg(target_os = "linux")]
    {
        linux::set(enabled)
    }
}
