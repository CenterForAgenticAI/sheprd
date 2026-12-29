//! `serve-sim` itself, installed once per version from a committed lockfile,
//! and the token that keeps everyone else out of what it serves.
use super::{super::ErrorCode, error, server::tail};
use rustix::process::Signal;
use std::{
    fs::File,
    io::Write as _,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

/// Tested as one version: it drives private simulator frameworks, and a
/// newer one could change what it exposes. Raise it on purpose, with the
/// lockfile, which pins every package it brings by its hash.
pub(super) const VERSION: &str = "0.1.50";
const MANIFEST: &str = include_str!("serve-sim/package.json");
pub(super) const LOCKFILE: &str = include_str!("serve-sim/package-lock.json");
const POLL: Duration = Duration::from_millis(100);

/// The script that runs `serve-sim`, inside its folder.
pub(super) fn script(folder: &Path) -> PathBuf {
    folder.join("node_modules/serve-sim/dist/serve-sim.js")
}

/// Installs `serve-sim` in `dir` unless it is there already, and returns its
/// script. No package's install script runs, and npm refuses any download
/// that does not match the lockfile.
pub(super) fn install(npm: &Path, dir: &Path, limit: Duration) -> crate::Result<PathBuf> {
    // Held throughout, so two simulators opened at once share one download.
    let _lock = super::server::lock(&dir.join("install.lock"))?;
    let folder = dir.join(format!("serve-sim-{VERSION}"));
    let current = std::fs::read(folder.join("package-lock.json"))
        .is_ok_and(|installed| installed == LOCKFILE.as_bytes());
    if current && script(&folder).is_file() {
        return Ok(script(&folder));
    }
    eprintln!("Downloading serve-sim {VERSION} from npm, the first time only…");
    // Moved into place only when whole: a folder with that name is complete.
    let fresh = tempfile::Builder::new()
        .prefix("installing-")
        .tempdir_in(dir)?;
    std::fs::write(fresh.path().join("package.json"), MANIFEST)?;
    std::fs::write(fresh.path().join("package-lock.json"), LOCKFILE)?;
    let log_path = dir.join("install.log");
    let log = File::create(&log_path)?;
    let mut command = sheprd_client::new_command(npm);
    command
        .args(["ci", "--ignore-scripts", "--omit=dev"])
        .args(["--no-audit", "--no-fund"])
        .current_dir(fresh.path())
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    let mut child = super::server::spawn(&mut command)?;
    let until = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= until {
            super::server::signal_child(&child, Signal::KILL);
            let _ = child.wait();
            return Err(error(
                ErrorCode::Timeout,
                "Downloading serve-sim from npm took too long",
            ));
        }
        std::thread::sleep(POLL);
    };
    if !status.success() || !script(fresh.path()).is_file() {
        return Err(error(
            ErrorCode::Failed,
            format!("npm could not install serve-sim: {}", tail(&log_path)),
        ));
    }
    if folder.exists() {
        std::fs::remove_dir_all(&folder)?;
    }
    std::fs::rename(fresh.keep(), &folder)?;
    Ok(script(&folder))
}

/// The token every live view of this user asks for, made on first use. One
/// for all of them: a browser keeps one sign-in per host name, whatever the
/// port, so a second token would sign the first page out.
pub(super) fn token(dir: &Path) -> crate::Result<String> {
    let _lock = super::server::lock(&dir.join("token.lock"))?;
    let path = dir.join("token");
    match std::fs::read_to_string(&path) {
        Ok(token) if token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            return Ok(token);
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    // Two v4 ids, from the system's random source: 244 random bits.
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    // Readable by its owner alone, as every temporary file is made.
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(token.as_bytes())?;
    file.persist(&path).map_err(|error| error.error)?;
    Ok(token)
}
