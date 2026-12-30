//! One Firecracker process, and the end of what it printed.

use crate::{
    Error, Result,
    backend::child::{end_with_parent, keep_tail},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

const STOP_POLL: Duration = Duration::from_millis(20);
/// How much of the guest's console an error quotes.
const QUOTED_CHARS: usize = 600;

/// A running Firecracker. Dropping it ends the process and removes its
/// sockets.
pub struct FirecrackerProcess {
    child: Mutex<Child>,
    output: Arc<Mutex<String>>,
    runtime_dir: PathBuf,
}

impl FirecrackerProcess {
    /// Boots the guest `config` describes. Without an API socket, nothing can
    /// change the machine once it runs. Firecracker's own system call filter
    /// is on, as it is by default.
    pub fn spawn(program: &Path, config: &Path, runtime_dir: &Path) -> Result<Self> {
        Self::launch(program, Some(config), runtime_dir, None)
    }

    /// The API is enabled only for a dedicated template builder or a new,
    /// unconfigured process about to load that template.
    pub(super) fn with_api(
        program: &Path,
        config: Option<&Path>,
        runtime_dir: &Path,
        socket: &Path,
    ) -> Result<Self> {
        Self::launch(program, config, runtime_dir, Some(socket))
    }

    fn launch(
        program: &Path,
        config: Option<&Path>,
        runtime_dir: &Path,
        api: Option<&Path>,
    ) -> Result<Self> {
        let cannot =
            |source: io::Error| Error::Framework(format!("cannot start Firecracker: {source}"));
        // One pipe for what Firecracker logs and what the guest's console says.
        let (reader, writer) = io::pipe().map_err(cannot)?;
        let mut command = sheprd_client::new_command(program);
        if let Some(socket) = api {
            command.arg("--api-sock").arg(socket);
            if config.is_some() {
                // The builder uses a relative vsock path, private to this process.
                command.current_dir(runtime_dir);
            }
        } else {
            command.arg("--no-api");
        }
        if let Some(config) = config {
            command.arg("--config-file").arg(config);
        }
        command
            .stdin(Stdio::null())
            .stdout(writer.try_clone().map_err(cannot)?)
            .stderr(writer);
        end_with_parent(&mut command);

        let output = Arc::new(Mutex::new(String::new()));
        let tail = Arc::clone(&output);
        let (started, starting) = mpsc::sync_channel(1);
        // The kernel ends the process with the thread that started it, so
        // that thread stays to read its output.
        thread::Builder::new()
            .name("sheprd-firecracker".to_owned())
            .spawn(move || {
                let child = command.spawn();
                // It holds the pipe's other end, which would keep it open.
                drop(command);
                let running = child.is_ok();
                if started.send(child).is_ok() && running {
                    keep_tail(reader, &tail);
                }
            })
            .map_err(cannot)?;
        let child = starting
            .recv()
            .map_err(|_| Error::Framework("cannot start Firecracker".to_owned()))?
            .map_err(cannot)?;
        Ok(Self {
            child: Mutex::new(child),
            output,
            runtime_dir: runtime_dir.to_owned(),
        })
    }

    pub(super) fn saw_line(&self, marker: &str) -> bool {
        self.output
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lines()
            .any(|line| line == marker)
    }

    /// Why it is no longer running, or `None` while it is.
    pub fn exited(&self) -> Option<String> {
        let status = match self.lock().try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status.to_string(),
            Err(error) => error.to_string(),
        };
        let output = self.output.lock().unwrap_or_else(PoisonError::into_inner);
        Some(format!("Firecracker ended ({status}): {}", quoted(&output)))
    }

    /// Waits up to `limit` for the guest to shut down, then ends it.
    pub fn wait(self, limit: Duration) {
        let deadline = Instant::now() + limit;
        while self.exited().is_none() && Instant::now() < deadline {
            thread::sleep(STOP_POLL);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for FirecrackerProcess {
    fn drop(&mut self) {
        let mut child = self.lock();
        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_dir_all(&self.runtime_dir);
    }
}

/// The end of `output` on one line. The guest wrote part of it, so nothing
/// that could drive a terminal is kept.
fn quoted(output: &str) -> String {
    let clean: Vec<char> = output
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    clean[clean.len().saturating_sub(QUOTED_CHARS)..]
        .iter()
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn spawn(script: &str) -> (tempfile::TempDir, Result<FirecrackerProcess>) {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("firecracker");
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let runtime = dir.path().join("run");
        fs::create_dir(&runtime).unwrap();
        let process = FirecrackerProcess::spawn(&program, Path::new("vm.json"), &runtime);
        (dir, process)
    }

    #[test]
    fn an_early_end_says_why_without_control_characters() {
        let (_dir, process) = spawn("printf 'bad \\033[31mkernel\\n' >&2; exit 3");
        let process = process.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let said = loop {
            // The output may be read a moment after the process is gone.
            match process.exited() {
                Some(said) if said.contains("kernel") => break said,
                _ => assert!(Instant::now() < deadline),
            }
            thread::sleep(STOP_POLL);
        };
        assert!(said.contains("exit status: 3"), "{said}");
        assert!(!said.contains('\u{1b}'));
    }

    #[test]
    fn dropping_it_ends_the_process_and_removes_its_sockets() {
        let (dir, process) = spawn("exec sleep 600");
        let process = process.unwrap();
        assert_eq!(process.exited(), None);
        let pid = process.lock().id();
        drop(process);
        assert!(!Path::new(&format!("/proc/{pid}")).exists());
        assert!(!dir.path().join("run").exists());
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("firecracker");
        assert!(FirecrackerProcess::spawn(&missing, Path::new("vm.json"), dir.path()).is_err());
    }
}
