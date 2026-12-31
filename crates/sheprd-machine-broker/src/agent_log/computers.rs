//! SSH connections to the computers whose agents log here.
//!
//! This computer connects out, as the person does in a terminal, and `ssh -R`
//! opens a port on the other one's loopback that leads to the log and nothing
//! else. So neither side needs an open port on a network, and nothing is
//! installed there.

use crate::{Error, Result, auth::replace_private_file};
use serde::{Deserialize, Serialize};
use sheprd_machine_broker_client::protocol::{LogComputer, LogLink, validate_ssh_host};
use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(crate) const MAX_COMPUTERS: usize = 16;
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// What the other computer says once the port is open.
const READY: &str = "sheprd-log-ready";
const READY_TIMEOUT: Duration = Duration::from_secs(45);
const LOOK: Duration = Duration::from_millis(200);
const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(60);
/// When only the person can fix it. Rare, so that a server does not take the
/// tries for an attack.
const SLOW_RETRY: Duration = Duration::from_secs(10 * 60);
const MAX_STDERR: u64 = 16 * 1024;
const ID_BYTES: usize = 8;

/// What agents elsewhere are led to: a port here, open while this is kept.
pub(crate) struct Listener {
    pub(crate) port: u16,
    pub(crate) _keep: Box<dyn Send>,
}

type Listen = Box<dyn Fn() -> Result<Listener> + Send>;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Saved {
    host: String,
    port: u16,
    /// Names this connection on the other computer, where another person's
    /// may use the same account and port.
    #[serde(default)]
    id: String,
}

impl Saved {
    /// Edited by hand, it must not become an option of `ssh`, nor a command
    /// on the other computer.
    fn is_valid(&self) -> bool {
        validate_ssh_host(&self.host).is_ok()
            && self.port >= 1024
            && self.id.len() == ID_BYTES * 2
            && self.id.bytes().all(|byte| byte.is_ascii_hexdigit())
    }
}

pub(crate) struct Computers {
    path: PathBuf,
    ssh: OsString,
    state: Mutex<State>,
}

struct State {
    /// Opens the log's port, when the first computer needs it. `None` once
    /// closed.
    listen: Option<Listen>,
    listener: Option<Listener>,
    links: Vec<Link>,
}

struct Link {
    saved: Saved,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

struct Shared {
    now: Mutex<Now>,
    changed: Condvar,
}

struct Now {
    link: LogLink,
    stop: bool,
    /// The person asked to try again without waiting.
    hurry: bool,
}

impl Computers {
    /// Connects to the computers in the file at `path`.
    pub(crate) fn open(path: PathBuf, ssh: OsString, listen: Listen) -> Self {
        let computers = Self {
            path,
            ssh,
            state: Mutex::new(State {
                listen: Some(listen),
                listener: None,
                links: Vec::new(),
            }),
        };
        match computers.load() {
            Ok(saved) => {
                let mut state = computers.state();
                for saved in saved.into_iter().take(MAX_COMPUTERS) {
                    if let Err(error) = computers.start(&mut state, saved) {
                        tracing::warn!(%error, "Agents on another computer cannot log here");
                    }
                }
            }
            Err(error) => {
                tracing::warn!(%error, "Cannot read the computers whose agents log here");
            }
        }
        computers
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(&self) -> Result<Vec<Saved>> {
        let size = match std::fs::metadata(&self.path) {
            Ok(meta) => meta.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        if size > MAX_FILE_BYTES {
            return Err(Error::InvalidRequest("the file is too large".into()));
        }
        let saved: Vec<Saved> = serde_json::from_slice(&std::fs::read(&self.path)?)
            .map_err(|error| Error::Internal(error.to_string()))?;
        Ok(saved.into_iter().filter(Saved::is_valid).collect())
    }

    fn save(&self, state: &State) -> Result<()> {
        let saved: Vec<&Saved> = state.links.iter().map(|link| &link.saved).collect();
        let json = serde_json::to_vec_pretty(&saved)
            .map_err(|error| Error::Internal(error.to_string()))?;
        replace_private_file(&self.path, &json)
    }

    pub(crate) fn list(&self) -> Vec<LogComputer> {
        self.state().links.iter().map(Link::describe).collect()
    }

    /// Connects to `host`, or tries again at once when it is known.
    pub(crate) fn add(&self, host: &str) -> Result<LogComputer> {
        validate_ssh_host(host).map_err(|error| Error::InvalidRequest(error.to_string()))?;
        let mut state = self.state();
        if let Some(link) = state.links.iter().find(|link| link.saved.host == host) {
            link.shared.now().hurry = true;
            link.shared.changed.notify_all();
            return Ok(link.describe());
        }
        if state.links.len() >= MAX_COMPUTERS {
            return Err(Error::CapacityFull(format!(
                "agents on {MAX_COMPUTERS} computers log here already; remove one first"
            )));
        }
        let saved = Saved {
            host: host.to_owned(),
            port: random_port(&state.links)?,
            id: random_id()?,
        };
        self.start(&mut state, saved)?;
        if let Err(error) = self.save(&state) {
            if let Some(link) = state.links.pop() {
                link.end();
            }
            return Err(error);
        }
        state
            .links
            .last()
            .map(Link::describe)
            .ok_or_else(|| Error::Internal("the computer was not kept".into()))
    }

    pub(crate) fn remove(&self, host: &str) -> Result<()> {
        let link = {
            let mut state = self.state();
            let Some(index) = state.links.iter().position(|link| link.saved.host == host) else {
                return Err(Error::NotFound(format!("computer {host}")));
            };
            let link = state.links.remove(index);
            if let Err(error) = self.save(&state) {
                state.links.insert(index, link);
                return Err(error);
            }
            link
        };
        link.end();
        Ok(())
    }

    /// Ends every connection and closes the port, for good.
    pub(crate) fn close(&self) {
        let (links, listener) = {
            let mut state = self.state();
            state.listen = None;
            (std::mem::take(&mut state.links), state.listener.take())
        };
        for link in &links {
            link.shared.now().stop = true;
            link.shared.changed.notify_all();
        }
        for link in links {
            link.end();
        }
        drop(listener);
    }

    fn start(&self, state: &mut State, saved: Saved) -> Result<()> {
        let local = match &state.listener {
            Some(listener) => listener.port,
            None => {
                let listen = state
                    .listen
                    .as_ref()
                    .ok_or_else(|| Error::Busy("the broker is stopping".into()))?;
                let listener = listen()?;
                let port = listener.port;
                state.listener = Some(listener);
                port
            }
        };
        let shared = Arc::new(Shared {
            now: Mutex::new(Now {
                link: LogLink::Connecting,
                stop: false,
                hurry: false,
            }),
            changed: Condvar::new(),
        });
        let ssh = Ssh {
            program: self.ssh.clone(),
            host: saved.host.clone(),
            port: saved.port,
            id: saved.id.clone(),
            local,
        };
        let theirs = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("agent-log-ssh".into())
            .spawn(move || keep_connected(&ssh, &theirs))?;
        state.links.push(Link {
            saved,
            shared,
            thread: Some(thread),
        });
        Ok(())
    }
}

impl Drop for Computers {
    fn drop(&mut self) {
        self.close();
    }
}

impl Link {
    fn describe(&self) -> LogComputer {
        LogComputer {
            host: self.saved.host.clone(),
            port: self.saved.port,
            link: self.shared.now().link.clone(),
        }
    }

    fn end(mut self) {
        self.shared.now().stop = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Shared {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits up to `time`. Returns whether to stop.
    fn wait(&self, time: Duration, until_hurried: bool) -> bool {
        let guard = self.now();
        let (mut now, _) = self
            .changed
            .wait_timeout_while(guard, time, |now| {
                !now.stop && !(until_hurried && now.hurry)
            })
            .unwrap_or_else(PoisonError::into_inner);
        if until_hurried {
            now.hurry = false;
        }
        now.stop
    }
}

fn keep_connected(ssh: &Ssh, shared: &Shared) {
    let mut wait = FIRST_RETRY;
    loop {
        {
            let mut now = shared.now();
            // What went wrong stays on show until it works.
            if now.link == LogLink::Connected {
                now.link = LogLink::Connecting;
            }
        }
        let Some(ended) = ssh.connect(shared) else {
            return;
        };
        if ended.worked {
            wait = FIRST_RETRY;
        }
        tracing::info!(host = %ssh.host, reason = %ended.failure.words(&ssh.host), "The agent log's SSH connection ended");
        if ended.failure == Failure::PortTaken {
            ssh.free_port(shared);
        }
        shared.now().link = LogLink::Failed {
            reason: ended.failure.words(&ssh.host),
        };
        let pause = if ended.failure.needs_a_person() {
            SLOW_RETRY
        } else {
            wait
        };
        if shared.wait(pause, true) {
            return;
        }
        wait = (wait * 2).min(LAST_RETRY);
    }
}

struct Ended {
    /// Whether agents there could log before it ended.
    worked: bool,
    failure: Failure,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Failure {
    HostKey,
    Other(String),
    /// Mostly this computer's own last connection, which the other one has
    /// not noticed is gone.
    PortTaken,
    SignIn,
    TimedOut,
}

impl Failure {
    fn of(stderr: &str) -> Self {
        let lower = stderr.to_ascii_lowercase();
        if lower.contains("port forwarding failed") {
            Self::PortTaken
        } else if lower.contains("host key verification failed")
            || lower.contains("host identification has changed")
        {
            Self::HostKey
        } else if lower.contains("permission denied")
            || lower.contains("too many authentication failures")
        {
            Self::SignIn
        } else {
            let last = stderr
                .lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .unwrap_or("The SSH connection ended");
            let clean: String = last.chars().filter(|c| !c.is_control()).take(200).collect();
            Self::Other(clean)
        }
    }

    fn needs_a_person(&self) -> bool {
        matches!(self, Self::HostKey | Self::SignIn)
    }

    fn words(&self, host: &str) -> String {
        match self {
            Self::HostKey => {
                format!("{host} is not trusted yet. Run ssh {host} once in a terminal, then retry.")
            }
            Self::Other(line) => line.clone(),
            Self::PortTaken => {
                "The port on that computer is in use. Trying again. If this stays, disconnect that computer and set it up again.".to_owned()
            }
            Self::SignIn => {
                format!("SSH could not sign in to {host}. It must work without typing a password.")
            }
            Self::TimedOut => "That computer did not answer in time.".to_owned(),
        }
    }
}

struct Ssh {
    program: OsString,
    host: String,
    /// On the other computer.
    port: u16,
    id: String,
    /// Here.
    local: u16,
}

impl Ssh {
    // The broker does not run on Windows, where this would open a console.
    #[allow(clippy::disallowed_methods)]
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.arg("-T");
        for option in [
            // Nobody is there to answer a question.
            "BatchMode=yes",
            "ConnectTimeout=15",
            // A connection of the person's own must not carry this one, nor
            // end with it.
            "ControlMaster=no",
            "ControlPath=none",
            "ForwardAgent=no",
            "ForwardX11=no",
            "PermitLocalCommand=no",
            "ServerAliveCountMax=3",
            "ServerAliveInterval=15",
        ] {
            command.args(["-o", option]);
        }
        command
    }

    /// Names the process that holds the port on the other computer.
    fn marker(&self) -> String {
        format!("sheprd-agent-log-{}", self.id)
    }

    /// Opens the port there and keeps it open. Returns how it ended, or
    /// `None` when asked to stop.
    fn connect(&self, shared: &Shared) -> Option<Ended> {
        let mut command = self.command();
        command
            .args(["-o", "ExitOnForwardFailure=yes", "-R"])
            .arg(format!("127.0.0.1:{}:127.0.0.1:{}", self.port, self.local))
            .args(["--", &self.host])
            // `ssh` runs this once the port is open. It ends with this
            // program, whose end closes its input, so nothing is left behind.
            .arg(format!(
                "echo {READY}; exec sh -c 'cat >/dev/null; :' {}",
                self.marker()
            ));
        let mut running = match Running::start(command) {
            Ok(running) => running,
            Err(error) => {
                return Some(Ended {
                    worked: false,
                    failure: Failure::Other(format!("Cannot run ssh: {error}")),
                });
            }
        };
        let started = Instant::now();
        let mut worked = false;
        loop {
            if shared.wait(LOOK, false) {
                return None;
            }
            if !worked && running.is_ready() {
                worked = true;
                shared.now().link = LogLink::Connected;
                tracing::info!(host = %self.host, port = self.port, "Agents there can log here");
            }
            if running.has_ended() {
                return Some(Ended {
                    worked,
                    failure: Failure::of(&running.stderr()),
                });
            }
            if !worked && started.elapsed() > READY_TIMEOUT {
                return Some(Ended {
                    worked,
                    failure: Failure::TimedOut,
                });
            }
        }
    }

    /// Ends this computer's last connection on the other one, which holds the
    /// port when a network change cut it off. Only a process that bears this
    /// connection's own name, and the `sshd` it belongs to, are ended.
    fn free_port(&self, shared: &Shared) {
        // The brackets keep the search from finding itself.
        let marker = self.marker().replacen('s', "[s]", 1);
        let mut command = self.command();
        command.args(["--", &self.host]).arg(format!(
            "sh -c 'for p in $(pgrep -u \"$(id -u)\" -f \"{marker}\\$\"); do \
                q=$(ps -o ppid= -p \"$p\" | tr -d \" \"); \
                case $(ps -o comm= -p \"$q\") in *sshd*) kill \"$q\";; esac; kill \"$p\"; done'"
        ));
        let Ok(mut running) = Running::start(command) else {
            return;
        };
        let started = Instant::now();
        while !running.has_ended() && started.elapsed() < READY_TIMEOUT {
            if shared.wait(LOOK, false) {
                return;
            }
        }
    }
}

/// An `ssh` that ends with this value.
struct Running {
    child: Child,
    _stdin: Option<ChildStdin>,
    ready: Arc<std::sync::atomic::AtomicBool>,
    stderr: Option<JoinHandle<String>>,
}

impl Running {
    fn start(mut command: Command) -> std::io::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        // From here a failure still ends the process.
        let mut running = Self {
            _stdin: child.stdin.take(),
            child,
            ready: Arc::clone(&ready),
            stderr: None,
        };
        if let Some(stdout) = stdout {
            thread::Builder::new()
                .name("agent-log-ssh-out".into())
                .spawn(move || {
                    let mut reader = BufReader::new(stdout);
                    // A shell may greet first, but not without end.
                    let mut line = Vec::new();
                    while reader
                        .by_ref()
                        .take(4096)
                        .read_until(b'\n', &mut line)
                        .is_ok_and(|read| read > 0)
                    {
                        if line.trim_ascii() == READY.as_bytes() {
                            ready.store(true, std::sync::atomic::Ordering::Release);
                        }
                        line.clear();
                    }
                })?;
        }
        if let Some(stderr) = stderr {
            running.stderr = Some(
                thread::Builder::new()
                    .name("agent-log-ssh-err".into())
                    .spawn(move || {
                        let mut stderr = stderr;
                        let mut kept = Vec::new();
                        let _ = stderr.by_ref().take(MAX_STDERR).read_to_end(&mut kept);
                        // Read on, or a talkative `ssh` would stop at a full pipe.
                        let _ = std::io::copy(&mut stderr, &mut std::io::sink());
                        String::from_utf8_lossy(&kept).into_owned()
                    })?,
            );
        }
        Ok(running)
    }

    fn is_ready(&self) -> bool {
        self.ready.load(std::sync::atomic::Ordering::Acquire)
    }

    fn has_ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    /// What it complained about, once it has ended.
    fn stderr(&mut self) -> String {
        self.stderr
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A port agents keep in their settings, so it is chosen once. Below those
/// systems hand out by themselves.
fn random_port(links: &[Link]) -> Result<u16> {
    for _ in 0..64 {
        let mut bytes = [0u8; 2];
        getrandom::fill(&mut bytes).map_err(|error| Error::Randomness(error.to_string()))?;
        let port = 20_000 + u16::from_le_bytes(bytes) % 10_000;
        if links.iter().all(|link| link.saved.port != port) {
            return Ok(port);
        }
    }
    Err(Error::Internal("no free port was found".into()))
}

fn random_id() -> Result<String> {
    let mut bytes = [0u8; ID_BYTES];
    getrandom::fill(&mut bytes).map_err(|error| Error::Randomness(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(all(test, unix))]
mod tests;
