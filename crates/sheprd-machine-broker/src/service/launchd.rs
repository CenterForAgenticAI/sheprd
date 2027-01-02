//! Loading the LaunchAgent, and putting a new one in the place of an old one.

use super::{
    MACOS_LABEL, ServiceConfig, ServiceStatus, definition_path, macos_domain, render_launchd_plist,
    run_command, status,
};
use crate::{Error, Result};
use sheprd_machine_broker_client::{Client, paths};
use std::{
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    process::Output,
    thread,
    time::{Duration, Instant},
};

/// How long an old service may take to end. launchd kills it well before.
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(25);
/// How long a new one may take until it has its socket. Long enough for a slow
/// Mac to check a new program, and for launchd to start it a second time.
const BIND_TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(50);

/// Installs and starts the per-user background broker service. Returns once it
/// has its socket, and leaves none loaded when it does not get it.
pub fn install(config: &ServiceConfig) -> Result<ServiceStatus> {
    let path = definition_path()?;
    let socket = config
        .socket
        .clone()
        .map_or_else(paths::service_socket_path, Ok)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Some(log_parent) = config.log_path.parent()
        && !log_parent.as_os_str().is_empty()
    {
        fs::create_dir_all(log_parent)?;
    }
    // A menu bar takes this lock before it binds a broker of its own, which
    // would leave none to the service. It is held until the service has the
    // socket, or is unloaded again.
    let mut definition = lock(
        &path,
        File::options().create(true).truncate(false).write(true),
    )?;
    definition.set_len(0)?;
    definition.write_all(render_launchd_plist(MACOS_LABEL, config).as_bytes())?;

    Launchd::new(|args| run_command("launchctl", args))
        .replace(&path, || {
            status().is_ok_and(|status| status.pid.is_some_and(|pid| owns(&socket, pid)))
        })
        .map_err(|error| match error {
            Error::Busy(reason) => Error::Busy(format!(
                "{reason} at {}. Another broker may be using it; see {}",
                socket.display(),
                config.log_path.display()
            )),
            error => error,
        })?;
    status()
}

/// Stops and removes the per-user background broker service.
pub fn uninstall() -> Result<()> {
    let path = definition_path()?;
    // Not while it is being installed.
    let definition = match lock(&path, File::options().read(true)) {
        Ok(file) => Some(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let target = format!("{}/{MACOS_LABEL}", macos_domain());
    let _ = run_command("launchctl", &["bootout", &target]);
    if definition.is_some() {
        fs::remove_file(&path)?;
    }
    Ok(())
}

/// Opens the file at `path` and waits for its lock. The one who had it may
/// have removed the file, and a lock on that one would keep nobody out.
fn lock(path: &Path, options: &fs::OpenOptions) -> io::Result<File> {
    loop {
        let file = options.open(path)?;
        file.lock()?;
        let held = file.metadata()?;
        match fs::metadata(path) {
            Ok(now) if (now.dev(), now.ino()) == (held.dev(), held.ino()) => return Ok(file),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
}

/// Whether the process `pid` is the one that answers at `socket`.
fn owns(socket: &Path, pid: u32) -> bool {
    Client::connect(socket).is_ok_and(|client| client.peer_pid() == Some(pid))
}

/// The service as launchd knows it. `run` calls `launchctl`.
struct Launchd<F> {
    run: F,
    domain: String,
    target: String,
    unload_timeout: Duration,
    bind_timeout: Duration,
}

impl<F: Fn(&[&str]) -> Result<Output>> Launchd<F> {
    fn new(run: F) -> Self {
        let domain = macos_domain();
        Self {
            run,
            target: format!("{domain}/{MACOS_LABEL}"),
            domain,
            unload_timeout: UNLOAD_TIMEOUT,
            bind_timeout: BIND_TIMEOUT,
        }
    }

    /// Loads `definition` in the place of what is loaded now, and waits until
    /// it `has_socket`. Unloads it if it never does: launchd would start it
    /// again and again.
    fn replace(&self, definition: &Path, has_socket: impl FnMut() -> bool) -> Result<()> {
        self.unload()?;
        let path = definition.to_string_lossy();
        let output = (self.run)(&["bootstrap", &self.domain, &path])?;
        if !output.status.success() {
            return Err(Error::Internal(format!(
                "launchctl bootstrap failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        if wait_until(self.bind_timeout, has_socket) {
            return Ok(());
        }
        self.unload()?;
        Err(Error::Busy(
            "the new background broker was stopped, as it did not get its socket".into(),
        ))
    }

    /// Unloads the service, if there is one, and waits until it is gone.
    /// `bootout` returns while the process may still be ending, and until it
    /// has, launchd refuses a new definition.
    fn unload(&self) -> Result<()> {
        let _ = (self.run)(&["bootout", &self.target]);
        let is_gone =
            || (self.run)(&["print", &self.target]).is_ok_and(|output| !output.status.success());
        if wait_until(self.unload_timeout, is_gone) {
            return Ok(());
        }
        Err(Error::Internal(
            "the background broker that was running did not stop".into(),
        ))
    }
}

/// Checks `done` until it is so or `timeout` has passed. Returns whether it is.
fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(POLL);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
