//! QEMU and optional `swtpm` process supervision and private `0700` runtime
//! socket directory management on Linux.

use super::{
    args::{LaunchSpec, RuntimePaths},
    swtpm::SwtpmProcess,
};
use crate::machine::{Error, Name, Result};
use std::{
    fs,
    io::Read as _,
    net::TcpListener,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
};

/// Creates a private `0700` runtime directory for `name`'s Unix sockets.
pub(crate) fn prepare_runtime(
    name: &Name,
    folder: &Path,
    needs_tcp_port: bool,
) -> Result<RuntimePaths> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .map(|runtime| runtime.join("sheprd").join("machines").join(name.as_str()))
        .unwrap_or_else(|| folder.join("run"));

    fs::create_dir_all(&base).map_err(|source| Error::Write {
        path: base.clone(),
        source,
    })?;
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).map_err(|source| {
        Error::Write {
            path: base.clone(),
            source,
        }
    })?;

    let qmp_sock = base.join("qmp.sock");
    let display_sock = base.join("display.sock");
    let agent_sock = base.join("agent.sock");
    let swtpm_sock = base.join("swtpm.sock");
    for stale in [&qmp_sock, &display_sock, &agent_sock, &swtpm_sock] {
        let _ = fs::remove_file(stale);
    }

    let agent_tcp_host_port = if needs_tcp_port {
        Some(reserve_ephemeral_loopback_port()?)
    } else {
        None
    };

    Ok(RuntimePaths {
        dir: base,
        qmp_sock,
        display_sock,
        agent_sock,
        swtpm_sock,
        agent_tcp_host_port,
    })
}

fn reserve_ephemeral_loopback_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|source| Error::Framework(format!("cannot allocate agent TCP port: {source}")))?;
    let port = listener
        .local_addr()
        .map_err(|source| Error::Framework(format!("cannot read agent TCP port: {source}")))?
        .port();
    Ok(port)
}

/// Running QEMU child process paired with any sibling `swtpm` process.
pub(crate) struct QemuProcess {
    child: Arc<Mutex<Option<Child>>>,
    swtpm: Arc<Mutex<Option<SwtpmProcess>>>,
    stderr_tail: Arc<Mutex<String>>,
    runtime_dir: PathBuf,
}

impl QemuProcess {
    /// Launches optional `swtpm` and then QEMU for `spec`.
    pub(crate) fn spawn(
        spec: &LaunchSpec,
        swtpm_bin: Option<&Path>,
        runtime: &RuntimePaths,
    ) -> Result<Self> {
        let swtpm = if spec.needs_swtpm {
            let bin = swtpm_bin.ok_or_else(|| {
                Error::Framework("swtpm is required for this VM but was not found".to_owned())
            })?;
            Some(SwtpmProcess::spawn(
                bin,
                &spec.swtpm_state_dir,
                &runtime.swtpm_sock,
            )?)
        } else {
            None
        };

        let mut child = Command::new(&spec.qemu_binary)
            .args(&spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| {
                Error::Framework(format!(
                    "cannot start {}: {source}",
                    spec.qemu_binary.display()
                ))
            })?;

        let stderr_tail = Arc::new(Mutex::new(String::new()));
        if let Some(mut stderr) = child.stderr.take() {
            let tail = stderr_tail.clone();
            let _ = thread::Builder::new()
                .name("sheprd-qemu-stderr".to_owned())
                .spawn(move || {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = stderr.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        let chunk = String::from_utf8_lossy(&buf[..n]);
                        if let Ok(mut guard) = tail.lock() {
                            guard.push_str(&chunk);
                            if guard.len() > 8192 {
                                let trim = guard.len() - 8192;
                                let at = (trim..guard.len())
                                    .find(|&idx| guard.is_char_boundary(idx))
                                    .unwrap_or(guard.len());
                                guard.drain(..at);
                            }
                        }
                    }
                });
        }

        Ok(Self {
            child: Arc::new(Mutex::new(Some(child))),
            swtpm: Arc::new(Mutex::new(swtpm)),
            stderr_tail,
            runtime_dir: runtime.dir.clone(),
        })
    }

    /// Last captured stderr lines from QEMU for diagnostics.
    pub(crate) fn stderr_summary(&self) -> String {
        self.stderr_tail
            .lock()
            .map(|guard| guard.trim().to_owned())
            .unwrap_or_default()
    }

    /// Checks whether QEMU has already exited early.
    pub(crate) fn try_exit_status(&self) -> Option<String> {
        let mut guard = self.child.lock().ok()?;
        let child = guard.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => {
                let stderr = self.stderr_summary();
                if stderr.is_empty() {
                    Some(format!("QEMU exited with {status}"))
                } else {
                    Some(format!("QEMU exited with {status}: {stderr}"))
                }
            }
            _ => None,
        }
    }

    /// Forcefully terminates QEMU and any sibling `swtpm`, reaping children and
    /// removing transient socket files.
    pub(crate) fn force_stop(&self) {
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Ok(mut guard) = self.swtpm.lock()
            && let Some(mut swtpm) = guard.take()
        {
            swtpm.stop();
        }
        let _ = fs::remove_dir_all(&self.runtime_dir);
    }

    /// Reaps QEMU after a graceful shutdown without sending `SIGKILL` unless needed.
    pub(crate) fn wait_stopped(&self) {
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.wait();
        }
        if let Ok(mut guard) = self.swtpm.lock()
            && let Some(mut swtpm) = guard.take()
        {
            swtpm.stop();
        }
        let _ = fs::remove_dir_all(&self.runtime_dir);
    }
}
