//! One `serve-sim` per simulator: started, found again, and stopped. Each
//! runs in a process group of its own, so it outlives this command, and
//! exits by itself once its simulator shuts down.
use super::{
    super::{ErrorCode, printable},
    devices::Device,
    error,
};
use rustix::process::{Pid, Signal, kill_process_group};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::{fs::DirBuilderExt as _, process::CommandExt as _},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

/// Tested as one version: it drives private simulator frameworks, and a
/// newer one could change what it exposes. Raise it on purpose.
pub(super) const PACKAGE: &str = "serve-sim@0.1.50";
/// Room for the first download and for a simulator to boot.
const START_LIMIT: Duration = Duration::from_secs(180);
const STOP_LIMIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Served {
    /// The process, which also leads its group.
    pub pid: i32,
    pub port: u16,
}

pub(super) struct Host {
    pub xcrun: PathBuf,
    pub npx: PathBuf,
    /// Where what runs is remembered, one file per simulator.
    pub dir: PathBuf,
    pub start_limit: Duration,
}

impl Host {
    pub(super) fn new() -> crate::Result<Self> {
        let state = sheprd_client::local_path::state_dir()
            .ok_or_else(|| error(ErrorCode::Failed, "HOME is not set"))?;
        Ok(Self {
            xcrun: "/usr/bin/xcrun".into(),
            npx: "npx".into(),
            dir: state.join("simulators"),
            start_limit: START_LIMIT,
        })
    }

    fn file(&self, udid: &str, extension: &str) -> PathBuf {
        self.dir.join(format!("{udid}.{extension}"))
    }

    /// The server of `udid` that still runs, going by the processes
    /// themselves: a process id in an old file may be anyone's by now.
    pub(super) fn running(&self, udid: &str) -> crate::Result<Option<Served>> {
        let text = match std::fs::read(self.file(udid, "json")) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let Ok(served) = serde_json::from_slice::<Served>(&text) else {
            return Ok(None);
        };
        Ok(owns_group(served.pid, udid)?.then_some(served))
    }

    /// Every simulator with a server on file.
    pub(super) fn served(&self) -> crate::Result<Vec<String>> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut udids = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
                && let Some(udid) = path.file_stem().and_then(|stem| stem.to_str())
                && uuid::Uuid::parse_str(udid).is_ok()
            {
                udids.push(udid.to_owned());
            }
        }
        udids.sort();
        Ok(udids)
    }

    /// Held while one command starts or stops `udid`, so two agents opening
    /// it at once share one server.
    fn lock(&self, udid: &str) -> crate::Result<File> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.file(udid, "lock"))?;
        file.lock()?;
        Ok(file)
    }

    /// Serves `device` and opens its page with `open`: the server, whether
    /// this call started it, and what `open` answered. When nothing could
    /// show the page, a server started here is ended. The lock is held until
    /// then, so no other caller can have begun to share that server.
    pub(super) fn show<T>(
        &self,
        device: &Device,
        open: impl FnOnce(u16) -> crate::Result<T>,
    ) -> crate::Result<(Served, bool, T)> {
        let _lock = self.lock(&device.udid)?;
        let (served, fresh) = self.serve(device)?;
        match open(served.port) {
            Ok(answer) => Ok((served, fresh, answer)),
            Err(error) => {
                if fresh {
                    self.end(&device.udid)?;
                }
                Err(error)
            }
        }
    }

    /// The server of `device`, and whether this call started it, once its
    /// page answers. The caller holds the lock.
    fn serve(&self, device: &Device) -> crate::Result<(Served, bool)> {
        let udid = &device.udid;
        if let Some(served) = self.running(udid)? {
            if answers(served.port) {
                return Ok((served, false));
            }
            end_group(served.pid, udid)?;
        }
        let log_path = self.file(udid, "log");
        let log = File::create(&log_path)?;
        let port = free_port()?;
        let mut command = sheprd_client::new_command(&self.npx);
        command
            .args(["--yes", PACKAGE, udid, "--host", "127.0.0.1", "--port"])
            .arg(port.to_string())
            .args(["--panes", "none", "--fit", "--exit-on-simulator-shutdown"])
            // The caller's own serve-sim settings could point it elsewhere.
            .env_remove("SERVE_SIM_DEVICE_SET")
            .env_remove("SERVE_SIM_URL")
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .process_group(0);
        let mut child = command.spawn().map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                error(
                    ErrorCode::Unsupported,
                    "Showing a simulator needs Node.js 20 or newer, with npx on the PATH",
                )
            } else {
                source.into()
            }
        })?;
        let pid = i32::try_from(child.id())
            .map_err(|_| error(ErrorCode::Failed, "The process id is out of range"))?;
        let served = Served { pid, port };
        let ready = self
            .remember(udid, &served)
            .and_then(|()| self.wait_until_ready(&mut child, port, device, &log_path));
        if let Err(error) = ready {
            signal_group(pid, Signal::KILL);
            let _ = child.wait();
            let _ = std::fs::remove_file(self.file(udid, "json"));
            return Err(error);
        }
        Ok((served, true))
    }

    fn remember(&self, udid: &str, served: &Served) -> crate::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        file.write_all(&serde_json::to_vec(served)?)?;
        file.persist(self.file(udid, "json"))
            .map_err(|error| error.error)?;
        Ok(())
    }

    fn wait_until_ready(
        &self,
        child: &mut std::process::Child,
        port: u16,
        device: &Device,
        log: &Path,
    ) -> crate::Result<()> {
        let until = Instant::now() + self.start_limit;
        loop {
            if child.try_wait()?.is_some() {
                return Err(error(
                    ErrorCode::Failed,
                    format!("serve-sim could not show {}: {}", device.name, tail(log)),
                ));
            }
            if answers(port) {
                return Ok(());
            }
            if Instant::now() >= until {
                return Err(error(
                    ErrorCode::Timeout,
                    format!(
                        "serve-sim did not show {} in time: {}",
                        device.name,
                        tail(log)
                    ),
                ));
            }
            std::thread::sleep(POLL);
        }
    }

    /// Stops showing `udid`, leaving the simulator itself running. Whether
    /// anything ran.
    pub(super) fn stop(&self, udid: &str) -> crate::Result<bool> {
        if !self.file(udid, "json").exists() {
            return Ok(false);
        }
        let _lock = self.lock(udid)?;
        self.end(udid)
    }

    /// [`Self::stop`] for a caller that holds the lock.
    fn end(&self, udid: &str) -> crate::Result<bool> {
        let running = self.running(udid)?;
        if let Some(served) = &running {
            end_group(served.pid, udid)?;
        }
        let _ = std::fs::remove_file(self.file(udid, "json"));
        Ok(running.is_some())
    }
}

/// Whether group `pid` holds a `serve-sim` of `udid`.
fn owns_group(pid: i32, udid: &str) -> crate::Result<bool> {
    let output = sheprd_client::new_command("ps")
        .args(["-A", "-ww", "-o", "pgid=,stat=,command="])
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(error(ErrorCode::Failed, "Could not list processes"));
    }
    let group = pid.to_string();
    Ok(String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some(group.as_str())
            && words.next().is_some_and(|state| !state.starts_with('Z'))
            && line.contains("serve-sim")
            && line.contains(udid)
    }))
}

fn signal_group(pid: i32, signal: Signal) {
    // A group of 1 or less would name this process's own, or everyone's.
    if pid > 1
        && let Some(group) = Pid::from_raw(pid)
    {
        let _ = kill_process_group(group, signal);
    }
}

/// Ends the group politely, then for certain. Checked again before each
/// signal, as the group may have ended by itself.
fn end_group(pid: i32, udid: &str) -> crate::Result<()> {
    if !owns_group(pid, udid)? {
        return Ok(());
    }
    signal_group(pid, Signal::TERM);
    let until = Instant::now() + STOP_LIMIT;
    while owns_group(pid, udid)? {
        if Instant::now() >= until {
            signal_group(pid, Signal::KILL);
            break;
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

/// Whether the page of a server on `port` loads.
fn answers(port: u16) -> bool {
    let ask = || -> std::io::Result<bool> {
        let limit = Duration::from_secs(2);
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.set_read_timeout(Some(limit))?;
        stream.set_write_timeout(Some(limit))?;
        // In one piece: `write!` would send each part by itself.
        let request =
            format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes())?;
        let mut status = [0; 12];
        stream.read_exact(&mut status)?;
        Ok(status.starts_with(b"HTTP/1.") && status.ends_with(b" 200"))
    };
    ask().unwrap_or(false)
}

/// The end of what a failed server printed, for a person.
fn tail(log: &Path) -> String {
    const BYTES: u64 = 2048;
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = File::open(log)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(BYTES)))?;
        let mut bytes = Vec::new();
        file.take(BYTES).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let text = String::from_utf8_lossy(&read().unwrap_or_default()).into_owned();
    let lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return "it printed nothing".into();
    }
    let last = lines[lines.len().saturating_sub(4)..].join(" | ");
    printable(&last, 600)
}
