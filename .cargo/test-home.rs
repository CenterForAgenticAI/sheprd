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

/// Has files made from here on, also by the test, closed to their group's and
/// others' writes. Built by bare rustc, this has no crate to ask with.
#[cfg(unix)]
fn close_to_group() {
    unsafe extern "C" {
        // `mode_t` is 16 bits on macOS and 32 on Linux, passed alike.
        safe fn umask(mask: std::ffi::c_uint) -> std::ffi::c_uint;
    }
    let was = umask(0o022) & 0o777;
    umask(was | 0o022);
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

    // Credential and socket folders refuse to be group-writable, which the
    // folders tests create would be under the umask 002 of some systems.
    #[cfg(unix)]
    close_to_group();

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

// Windows may deny deletion for some seconds after a test that built and ran a
// fixture executable: 1.6 were too few on a busy runner. Retry only the
// cleanup, never the test.
#[cfg(any(windows, test))]
const DELAYS_MS: [u64; 10] = [10, 25, 50, 100, 200, 400, 800, 1_600, 3_200, 5_000];

#[cfg(any(windows, test))]
fn windows_cleanup(
    mut remove: impl FnMut() -> io::Result<()>,
    delays_ms: &[u64],
) -> io::Result<()> {
    for &delay in delays_ms {
        match remove() {
            // Access denied, sharing violation, lock violation, directory not empty.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33 | 145)) => {
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
    remove()
}

/// Up to `most` files under `home`, or folders that are empty or unreadable.
fn left(home: &Path, most: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![home.to_owned()];
    while let Some(folder) = folders.pop() {
        let entries = fs::read_dir(&folder)
            .map(|entries| entries.flatten().collect::<Vec<_>>())
            .unwrap_or_default();
        if entries.is_empty() {
            found.push(folder);
        }
        for entry in entries {
            // Never through a link, which may lead out of the home.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
        if found.len() >= most {
            break;
        }
    }
    found.truncate(most);
    found
}

fn main() -> io::Result<()> {
    let home = new_home()?;
    let result = run(&home);
    #[cfg(windows)]
    let cleanup = windows_cleanup(|| fs::remove_dir_all(&home), &DELAYS_MS);
    #[cfg(not(windows))]
    let cleanup = fs::remove_dir_all(&home);
    if let Err(error) = cleanup {
        eprintln!("Failed to remove test home {}", home.display());
        // What is left names whoever still holds it.
        for path in left(&home, 20) {
            eprintln!("  left: {}", path.display());
        }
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

    let mut other = [Err(io::Error::from_raw_os_error(112)), Ok(())].into_iter();
    let error = windows_cleanup(|| other.next().unwrap(), &[0]).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(112));
}

#[test]
fn windows_cleanup_waits_seconds_but_is_bounded() {
    let total = DELAYS_MS.iter().sum::<u64>();
    assert!((10_000..15_000).contains(&total), "{total}");
}

#[test]
fn what_is_left_is_named_up_to_a_limit() {
    let home = new_home().unwrap();
    fs::create_dir_all(home.join("data/empty")).unwrap();
    fs::create_dir(home.join("fixture")).unwrap();
    fs::write(home.join("fixture/tool.exe"), "").unwrap();
    let mut all = left(&home, 20);
    all.sort();
    assert_eq!(
        all,
        [home.join("data/empty"), home.join("fixture/tool.exe")]
    );
    assert_eq!(left(&home, 1).len(), 1);
    fs::remove_dir_all(home).unwrap();
}
