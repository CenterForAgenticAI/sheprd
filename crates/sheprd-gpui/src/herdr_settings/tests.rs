use super::*;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{fs, path::Path};

// Every test in `edits` is Unix-only.
#[cfg(unix)]
mod edits;
mod input_settings;
mod pane_history;
#[cfg(unix)]
mod permissions;
mod reading;
mod save_safety;
// Saving is Unix-only; Windows refuses every shared edit.
#[cfg(unix)]
mod sidebar_rows;
#[cfg(unix)]
mod symlinks;
mod theme_palettes;

/// A folder for a test's config. Loading refuses a config that group or
/// others can write, so its files must be written as CI writes them, with
/// a umask of 022, not a developer shell's 002, which would make every
/// file and folder these tests write group-writable. Set once: CI's own.
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    #[cfg(unix)]
    {
        static UMASK: std::sync::Once = std::sync::Once::new();
        UMASK.call_once(|| {
            rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o022));
        });
    }
    tempfile::tempdir()
}

fn parsed(text: &str) -> Result<Settings, Error> {
    #[cfg(unix)]
    let snapshot = persistence::Snapshot {
        text: Some(text.into()),
        ..Default::default()
    };
    #[cfg(windows)]
    let snapshot = persistence::Snapshot {
        text: Some(text.into()),
    };
    Settings::parse(PathBuf::from("/fixture/herdr/config.toml"), snapshot)
}

fn source(error: &crate::Error) -> Option<&Error> {
    let mut cause: &(dyn std::error::Error + 'static) = error;
    loop {
        if let Some(error) = cause.downcast_ref::<Error>() {
            return Some(error);
        }
        cause = cause.source()?;
    }
}
