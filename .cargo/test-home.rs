//! CI's nextest runner. Compile once with rustc, before any test starts.
//! Keep the profile layout in sync with test-home.py (Cargo's fallback).
use std::env;
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

fn create(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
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

fn main() -> io::Result<()> {
    let home = new_home()?;
    let result = run(&home);
    fs::remove_dir_all(home)?;
    process::exit(result?)
}
