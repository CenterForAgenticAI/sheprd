//! One `serve-sim` per simulator: started, found again, and stopped. Each
//! runs in a process group of its own, so it outlives this command, and
//! exits by itself once its simulator shuts down.
use super::{
    super::{ErrorCode, printable},
    devices::Device,
    error, package,
};
use rustix::process::{Pid, Signal, kill_process_group};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::{fs::DirBuilderExt as _, process::CommandExt as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Room for the first download, and again for a simulator to boot.
const START_LIMIT: Duration = Duration::from_secs(180);
const STOP_LIMIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(100);
/// Keeps serve-sim from starting servers that ask for no token.
const ONE_PORT: &str = include_str!("one-port.cjs");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Served {
    /// The process, which also leads its group.
    pub pid: i32,
    pub port: u16,
}

pub(super) struct Host {
    pub xcrun: PathBuf,
    pub npm: PathBuf,
    pub node: PathBuf,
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
            npm: "npm".into(),
            node: "node".into(),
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
        lock(&self.file(udid, "lock"))
    }

    /// Serves `device` and opens its page with `open`, given the port and the
    /// token the page signs in with: the server, whether
    /// this call started it, and what `open` answered. When nothing could
    /// show the page, a server started here is ended. The lock is held until
    /// then, so no other caller can have begun to share that server.
    pub(super) fn show<T>(
        &self,
        device: &Device,
        open: impl FnOnce(u16, &str) -> crate::Result<T>,
    ) -> crate::Result<(Served, bool, T)> {
        let _lock = self.lock(&device.udid)?;
        self.retire_token(&device.udid)?;
        let token = package::token(&self.dir)?;
        let (served, fresh) = self.serve(device, &token)?;
        match open(served.port, &token) {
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
    fn serve(&self, device: &Device, token: &str) -> crate::Result<(Served, bool)> {
        let udid = &device.udid;
        if let Some(served) = self.running(udid)? {
            if announced(&self.file(udid, "log"), token) && guarded(served.port, token) {
                return Ok((served, false));
            }
            end_group(served.pid, udid)?;
        }
        let script = package::install(&self.npm, &self.dir, self.start_limit)?;
        let log_path = self.file(udid, "log");
        let log = File::create(&log_path)?;
        let port = free_port()?;
        let one_port = self.dir.join(format!("{udid}.cjs"));
        std::fs::write(&one_port, ONE_PORT)?;
        let mut command = sheprd_client::new_command(&self.node);
        command
            .arg("--require")
            .arg(one_port)
            .arg(script)
            .args([udid, "--host", "127.0.0.1", "--port"])
            .arg(port.to_string())
            // Naming its own address opens no tunnel. It makes the server ask
            // for the token here too, where other users' programs also reach.
            .arg(format!("--public-origin=http://127.0.0.1:{port}"))
            // The most it uses by itself: it would assume a slow tunnel's 5.
            .args(["--max-bitrate", "30"])
            .args(["--panes", "none", "--fit", "--exit-on-simulator-shutdown"])
            // Not an argument, which every user of the computer can list.
            .env("SERVE_SIM_AUTH_TOKEN", token)
            // The caller's own serve-sim settings could point it elsewhere.
            .env_remove("SERVE_SIM_DEVICE_SET")
            .env_remove("SERVE_SIM_URL")
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        let mut child = spawn(&mut command)?;
        let pid = i32::try_from(child.id())
            .map_err(|_| error(ErrorCode::Failed, "The process id is out of range"))?;
        let served = Served { pid, port };
        let ready = self
            .remember(udid, &served)
            .and_then(|()| self.wait_until_ready(&mut child, port, device, token));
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
        child: &mut Child,
        port: u16,
        device: &Device,
        token: &str,
    ) -> crate::Result<()> {
        let log = &self.file(&device.udid, "log");
        // It prints the token with its address, which is not for a message.
        let printed = || tail(log).replace(token, "…");
        let until = Instant::now() + self.start_limit;
        loop {
            if child.try_wait()?.is_some() {
                return Err(error(
                    ErrorCode::Failed,
                    format!("serve-sim could not show {}: {}", device.name, printed()),
                ));
            }
            if announced(log, token) && guarded(port, token) {
                return Ok(());
            }
            if Instant::now() >= until {
                return Err(error(
                    ErrorCode::Timeout,
                    format!(
                        "serve-sim did not show {} in time: {}",
                        device.name,
                        printed()
                    ),
                ));
            }
            std::thread::sleep(POLL);
        }
    }

    /// Forgets the token once no server uses it, so that a sign-in some other
    /// page on this computer was sent is worth nothing later. The caller holds
    /// the lock of `udid`.
    fn retire_token(&self, udid: &str) -> crate::Result<()> {
        let _lock = lock(&self.dir.join("token.lock"))?;
        if self.running(udid)?.is_some() {
            return Ok(());
        }
        for entry in std::fs::read_dir(&self.dir)? {
            let path = entry?.path();
            let Some(other) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| *stem != udid && uuid::Uuid::parse_str(stem).is_ok())
                .filter(|_| {
                    path.extension()
                        .is_some_and(|extension| extension == "lock")
                })
            else {
                continue;
            };
            // Whoever holds it may have read the token for a server that is
            // not on file yet.
            if File::open(&path)?.try_lock().is_err() || self.running(other)?.is_some() {
                return Ok(());
            }
        }
        match std::fs::remove_file(self.dir.join("token")) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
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
        self.retire_token(udid)?;
        Ok(running.is_some())
    }
}

/// An exclusive lock on the file at `path`, in a folder only its owner reads.
pub(super) fn lock(path: &Path) -> crate::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

/// Starts one of Node's programs, leading a process group of its own.
pub(super) fn spawn(command: &mut Command) -> crate::Result<Child> {
    command.process_group(0).spawn().map_err(|source| {
        if source.kind() == std::io::ErrorKind::NotFound {
            error(
                ErrorCode::Unsupported,
                "Showing a simulator needs Node.js 20 or newer, with node and npm on the PATH",
            )
        } else {
            source.into()
        }
    })
}

/// Signals the group a child from [`spawn`] leads.
pub(super) fn signal_child(child: &Child, signal: Signal) {
    if let Ok(pid) = i32::try_from(child.id()) {
        signal_group(pid, signal);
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

/// The page of the server on `port`. Its address, not `localhost`: the server
/// listens on IPv4 alone, so another user could take the same port on `::1`,
/// where a browser may look first, and be handed the token.
pub(super) fn address(port: u16) -> String {
    format!("http://{}:{port}/", Ipv4Addr::LOCALHOST)
}

/// Whether the server has printed its link, which it does only once the port
/// is its own. Until then someone else could hold the port, and must not be
/// sent the token.
fn announced(log: &Path, token: &str) -> bool {
    std::fs::read(log).is_ok_and(|text| String::from_utf8_lossy(&text).contains(token))
}

/// Whether the page on `port` loads with the token, and only with it.
fn guarded(port: u16, token: &str) -> bool {
    let ask = |sign_in: &str| -> std::io::Result<[u8; 12]> {
        let limit = Duration::from_secs(2);
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.set_read_timeout(Some(limit))?;
        stream.set_write_timeout(Some(limit))?;
        // In one piece: `write!` would send each part by itself.
        let request = format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{sign_in}Connection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes())?;
        let mut status = [0; 12];
        stream.read_exact(&mut status)?;
        Ok(status)
    };
    ask("").is_ok_and(|status| status.ends_with(b" 401"))
        && ask(&format!("Authorization: Bearer {token}\r\n"))
            .is_ok_and(|status| status.ends_with(b" 200"))
}

/// The end of what a failed server printed, for a person.
pub(super) fn tail(log: &Path) -> String {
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
