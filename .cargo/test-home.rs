//! CI's nextest runner. Compile once with rustc, before any test starts.
//! Keep the profile layout in sync with test-home.py (Cargo's fallback).
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

fn create(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    fs::create_dir(path)
}

fn new_home() -> io::Result<PathBuf> {
    let base = env::var_os("HERDR_TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let base = std::path::absolute(base)?;
    // Never reuse a directory left by a killed test, even after PID reuse.
    for attempt in 0..100 {
        let path = base.join(format!("sh-{:x}-{attempt}", process::id()));
        match create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn run(home: &Path) -> io::Result<i32> {
    let mut args = env::args_os().skip(1);
    let mut test = Command::new(args.next().ok_or(io::ErrorKind::InvalidInput)?);
    // A test that invokes Cargo must not inherit our CI-only override.
    test.args(args).env_remove(env!("SHEPRD_RUNNER_VAR"));
    for key in include_str!("test-home-unset").split_whitespace() {
        test.env_remove(key);
    }
    if let (Some(display), Some(runtime)) = (
        env::var_os("WAYLAND_DISPLAY").filter(|s| !s.is_empty()),
        env::var_os("XDG_RUNTIME_DIR"),
    ) {
        if Path::new(&runtime).is_absolute() && !Path::new(&display).is_absolute() {
            test.env("WAYLAND_DISPLAY", Path::new(&runtime).join(display));
        }
    }
    test.env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .env("HOME", home)
        .env("SHEPRD_TEST_HOME", home);
    for name in ["config", "data", "state", "cache", "runtime"] {
        let dir = home.join(name);
        create(&dir)?;
        let key = if name == "runtime" {
            "XDG_RUNTIME_DIR".into()
        } else {
            format!("XDG_{}_HOME", name.to_ascii_uppercase())
        };
        test.env(key, dir);
    }
    #[cfg(windows)]
    test.env("USERPROFILE", home)
        .env("APPDATA", home.join("config"))
        .env("LOCALAPPDATA", home.join("data"));

    let status = test.status()?;
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return Ok(128 + signal);
        }
    }
    Ok(status.code().unwrap_or(1))
}

/// Whether Windows refused because something still has the file open: access
/// denied, sharing violation, lock violation, or directory not empty.
#[cfg(any(windows, test))]
fn in_use(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32 | 33 | 145))
}

// Windows may deny deletion for a while after the last process using a
// fixture executable exits. Retry only the cleanup, never the test.
#[cfg(any(windows, test))]
fn windows_cleanup(
    mut remove: impl FnMut() -> io::Result<()>,
    delays_ms: &[u64],
) -> io::Result<()> {
    for &delay in delays_ms {
        match remove() {
            Err(e) if in_use(&e) => {
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
    remove()
}

fn main() -> io::Result<()> {
    let home = new_home()?;
    let result = run(&home);
    #[cfg(windows)]
    let cleanup = windows_cleanup(
        || fs::remove_dir_all(&home),
        &[10, 25, 50, 100, 200, 400, 800],
    );
    // It can outlast the retries. No other test uses this home and the
    // runner is thrown away, so leave it and report how the test went.
    #[cfg(windows)]
    let cleanup = cleanup.or_else(|error| {
        if !in_use(&error) {
            return Err(error);
        }
        eprintln!("Left test home {} behind: {error}", home.display());
        Ok(())
    });
    #[cfg(not(windows))]
    let cleanup = fs::remove_dir_all(&home);
    if let Err(error) = cleanup {
        eprintln!("Failed to remove test home {}", home.display());
        return Err(error);
    }
    process::exit(result?)
}

#[test]
fn windows_cleanup_retries_only_transient_failures() {
    let denied = || Err(io::Error::from_raw_os_error(5));
    let mut transient = [denied(), Ok(())].into_iter();
    windows_cleanup(|| transient.next().unwrap(), &[0]).unwrap();

    let mut persistent = [denied(), denied(), Ok(())].into_iter();
    let error = windows_cleanup(|| persistent.next().unwrap(), &[0]).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(5));
    assert!(in_use(&error));

    let mut other = [Err(io::Error::from_raw_os_error(112)), Ok(())].into_iter();
    let error = windows_cleanup(|| other.next().unwrap(), &[0]).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(112));
    assert!(!in_use(&error));
}
