//! Local forwards of a saved SSH host's listening ports. A worker thread owns
//! one `ssh -N` master per forward, private to that forward, and asks it for
//! the local listener with `ssh -O forward -L`. That request succeeds only once
//! this master itself holds the port, so a forward is never reported for a
//! port some other local process took first. Nothing reconnects; a forward
//! that ends stays ended until someone starts it again. Callers name the
//! remote port, so this knows nothing of how that port was found.
#[cfg(unix)]
use crate::control_dir::{ControlDir, control_path};
use crate::{Error, Result, catalog::validate_target, ssh};
use std::net::IpAddr;
use std::num::NonZeroU16;
use std::time::Instant;
#[cfg(unix)]
use std::{
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::Duration,
};

/// What a forward's worker reports: at most one `Listening`, then at most one
/// `Ended`. A forward stopped by its owner reports nothing more.
#[derive(Debug)]
pub enum ForwardEvent {
    /// This forward's own SSH listens on `127.0.0.1:<local_port>`.
    Listening { local_port: u16 },
    /// SSH exited, or never listened; it has been killed and reaped.
    Ended(Error),
}

/// The local port tried first for `remote`: the same number, except that a
/// privileged port moves up by 10000 (80 becomes 10080) so no local privilege
/// is needed. Orca's port forwarding remaps the same way.
pub fn preferred_local_port(remote: NonZeroU16) -> u16 {
    match remote.get() {
        port @ ..1024 => port + 10000,
        port => port,
    }
}

/// SSH connects within `ConnectTimeout` and authenticates without prompting,
/// so a master that has not opened its control socket by now never will.
#[cfg(unix)]
const READY_TIMEOUT: Duration = Duration::from_secs(30);
/// Asking a running master for a listener is local and quick.
#[cfg(unix)]
const FORWARD_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(unix)]
const STARTING_POLL: Duration = Duration::from_millis(50);
#[cfg(unix)]
const LISTENING_POLL: Duration = Duration::from_millis(250);

/// The master, shared so its owner can kill it at once while the worker
/// alone waits for it. Neither side holds the lock across a blocking call.
#[cfg(unix)]
#[derive(Default)]
struct Slot {
    stopped: bool,
    child: Option<Child>,
}

#[cfg(unix)]
fn lock(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One running forward. Dropping it stops the forward.
#[cfg(unix)]
pub struct PortForward {
    slot: Arc<Mutex<Slot>>,
    events: mpsc::Receiver<ForwardEvent>,
}

/// No SSH child is ever spawned on Windows, so this type has no values.
#[cfg(windows)]
pub enum PortForward {}

/// A dynamic port forward (`ssh -O forward -L`) riding the host's shared SSH
/// master so opening extra preview ports needs no new SSH or relay login.
/// Dropping or cancelling tears down the forward off the caller's thread.
#[cfg(unix)]
#[derive(Debug)]
pub struct SharedForward {
    state: Arc<Mutex<Option<SharedForwardState>>>,
}

#[cfg(unix)]
#[derive(Debug)]
struct SharedForwardState {
    lease: ssh::mux::ForwardLease,
    target: String,
    spec: String,
}

#[cfg(unix)]
impl SharedForward {
    /// Opens a loopback forward `127.0.0.1:<local>` -> `<address>:<remote>` on
    /// `target`'s shared SSH master, returning `Ok(None)` when no shared master
    /// is available so the caller can fall back to a dedicated SSH child.
    pub fn open(
        target: &str,
        local: u16,
        address: Option<IpAddr>,
        remote: u16,
        deadline: Instant,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<Self>> {
        validate_target(target)?;
        let lease = match ssh::mux::open_forward(target, deadline, &cancelled) {
            ssh::mux::OpenForward::Shared(lease) => lease,
            ssh::mux::OpenForward::Direct => return Ok(None),
            ssh::mux::OpenForward::Refused(failure) => {
                return Err(ssh::Error::Refused(failure).into());
            }
            ssh::mux::OpenForward::Cancelled => return Err(ssh::Error::Cancelled.into()),
            ssh::mux::OpenForward::Timeout => return Err(ssh::Error::Timeout.into()),
        };
        let spec = forward_spec(local, address, remote);
        let request = ssh::run(
            &mut control_forward_command(target, &lease.socket, "forward", &spec),
            FORWARD_TIMEOUT,
            &cancelled,
        );
        match request {
            Ok((status, _)) if status.success() => Ok(Some(Self {
                state: Arc::new(Mutex::new(Some(SharedForwardState {
                    lease,
                    target: target.to_owned(),
                    spec,
                }))),
            })),
            Ok((status, _)) => Err(Error::ForwardRefused(status)),
            Err(error) => Err(error),
        }
    }

    /// Whether the shared master carrying this forward is still running.
    pub fn alive(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|state| state.lease.master_alive())
    }

    /// Cancels the forward on its master off the caller's thread.
    pub fn cancel(&self) {
        let Some(state) = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return;
        };
        let cancel = move || {
            let mut command =
                control_forward_command(&state.target, &state.lease.socket, "cancel", &state.spec);
            let _ = ssh::run(&mut command, Duration::from_secs(5), || false);
            drop(state.lease);
        };
        if let Err(error) = thread::Builder::new()
            .name("herdr-forward-cancel".into())
            .spawn(cancel)
        {
            tracing::warn!(%error, "Cannot cancel shared SSH port forward off-thread");
        }
    }
}

#[cfg(unix)]
impl Drop for SharedForward {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(windows)]
#[derive(Debug)]
pub struct SharedForward;

#[cfg(windows)]
impl SharedForward {
    pub fn open(
        target: &str,
        _local: u16,
        _address: Option<IpAddr>,
        _remote: u16,
        _deadline: Instant,
        _cancelled: impl Fn() -> bool,
    ) -> Result<Option<Self>> {
        validate_target(target)?;
        Ok(None)
    }

    pub fn alive(&self) -> bool {
        false
    }

    pub fn cancel(&self) {}
}

#[cfg(unix)]
fn forward_spec(local: u16, address: Option<IpAddr>, remote: u16) -> String {
    match address {
        None => format!("127.0.0.1:{local}:localhost:{remote}"),
        Some(IpAddr::V4(address)) => format!("127.0.0.1:{local}:{address}:{remote}"),
        Some(IpAddr::V6(address)) => format!("127.0.0.1:{local}:[{address}]:{remote}"),
    }
}

/// Asks the master on `socket` to start (`forward`) or stop (`cancel`)
/// listening on loopback. It exits 0 only once that master did.
#[cfg(unix)]
fn control_forward_command(target: &str, socket: &Path, action: &str, spec: &str) -> Command {
    let mut command = crate::environment::command("ssh");
    command
        .args(["-o", "BatchMode=yes", "-o"])
        .arg(control_path(socket))
        .args(["-O", action, "-L", spec, "--", target]);
    command
}

#[cfg(unix)]
impl PortForward {
    /// Forwards `remote_port` on `target`'s loopback to a local port. Returns
    /// at once: running SSH and choosing the port happen on a worker thread.
    /// Reuses the host's shared SSH master when available, falling back to a
    /// private master otherwise.
    pub fn start(target: &str, remote_port: NonZeroU16) -> Result<Self> {
        Self::start_to(target, None, remote_port)
    }

    /// [`Self::start`] to exactly `address` on `target`. Without one, the host
    /// reads `localhost`, which can be its `::1`, where another of its users
    /// may listen on the same port.
    pub fn start_to(
        target: &str,
        address: Option<IpAddr>,
        remote_port: NonZeroU16,
    ) -> Result<Self> {
        validate_target(target)?;
        let shared_target = target.to_owned();
        let (master_target, forward_target) = (target.to_owned(), target.to_owned());
        let slot = Arc::new(Mutex::new(Slot::default()));
        let (sender, events) = mpsc::sync_channel(2);
        let shared = slot.clone();
        thread::Builder::new()
            .name("herdr-port-forward".into())
            .spawn(move || {
                match ssh::mux::open_forward(&shared_target, Instant::now() + READY_TIMEOUT, || {
                    lock(&shared).stopped
                }) {
                    ssh::mux::OpenForward::Shared(lease) => {
                        run_shared(
                            &shared,
                            &shared_target,
                            address,
                            remote_port,
                            lease,
                            &sender,
                        );
                        return;
                    }
                    ssh::mux::OpenForward::Direct => {}
                    ssh::mux::OpenForward::Cancelled => return,
                    ssh::mux::OpenForward::Timeout => {
                        let _ = sender.try_send(ForwardEvent::Ended(Error::ForwardTimeout));
                        return;
                    }
                    ssh::mux::OpenForward::Refused(failure) => {
                        let _ = sender
                            .try_send(ForwardEvent::Ended(ssh::Error::Refused(failure).into()));
                        return;
                    }
                }
                let result = run(
                    &shared,
                    remote_port,
                    READY_TIMEOUT,
                    move |socket| master_command(&master_target, socket),
                    move |socket, local_port| {
                        let spec = forward_spec(local_port, address, remote_port.get());
                        control_forward_command(&forward_target, socket, "forward", &spec)
                    },
                    &sender,
                );
                if let Err(error) = result {
                    let _ = sender.try_send(ForwardEvent::Ended(error));
                }
            })?;
        Ok(Self { slot, events })
    }

    #[cfg(test)]
    fn start_with(
        remote_port: NonZeroU16,
        ready_timeout: Duration,
        master: impl FnOnce(&Path) -> Command + Send + 'static,
        forward: impl Fn(&Path, u16) -> Command + Send + 'static,
    ) -> Result<Self> {
        let slot = Arc::new(Mutex::new(Slot::default()));
        // Two events at most, so the worker never blocks on a slow owner.
        let (sender, events) = mpsc::sync_channel(2);
        let shared = slot.clone();
        thread::Builder::new()
            .name("herdr-port-forward".into())
            .spawn(move || {
                let result = run(
                    &shared,
                    remote_port,
                    ready_timeout,
                    master,
                    forward,
                    &sender,
                );
                if let Err(error) = result {
                    let _ = sender.try_send(ForwardEvent::Ended(error));
                }
            })?;
        Ok(Self { slot, events })
    }

    /// The worker's next report, without waiting.
    pub fn try_event(&self) -> Option<ForwardEvent> {
        self.events.try_recv().ok()
    }

    /// Kills the master without waiting for it; the worker reaps it. Safe on
    /// the UI thread and while quitting, when the worker may never run again.
    pub fn stop(&self) {
        let mut slot = lock(&self.slot);
        slot.stopped = true;
        if let Some(child) = &mut slot.child {
            // A child the worker already reaped is not signalled again.
            let _ = child.kill();
        }
    }
}

#[cfg(unix)]
impl Drop for PortForward {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
impl PortForward {
    pub fn start(target: &str, remote_port: NonZeroU16) -> Result<Self> {
        Self::start_to(target, None, remote_port)
    }

    pub fn start_to(
        target: &str,
        _address: Option<IpAddr>,
        _remote_port: NonZeroU16,
    ) -> Result<Self> {
        validate_target(target)?;
        Err(ssh::Error::Unsupported.into())
    }

    pub fn try_event(&self) -> Option<ForwardEvent> {
        match *self {}
    }

    pub fn stop(&self) {
        match *self {}
    }
}

#[cfg(unix)]
enum Master {
    Running,
    Stopped,
    Ended(Error),
}

#[cfg(unix)]
fn master(slot: &Mutex<Slot>) -> Master {
    let mut slot = lock(slot);
    let Slot { stopped, child } = &mut *slot;
    match child {
        Some(child) if !*stopped => match child.try_wait() {
            Ok(None) => Master::Running,
            Ok(Some(status)) => Master::Ended(Error::ForwardExit(status)),
            Err(error) => Master::Ended(Error::Io(error)),
        },
        _ => Master::Stopped,
    }
}

#[cfg(unix)]
fn run_shared(
    slot: &Mutex<Slot>,
    target: &str,
    address: Option<IpAddr>,
    remote_port: NonZeroU16,
    lease: ssh::mux::ForwardLease,
    events: &mpsc::SyncSender<ForwardEvent>,
) {
    if lock(slot).stopped {
        return;
    }
    let mut refused = None;
    let mut active_spec = None;
    for attempt in 0..2 {
        let local_port = if attempt == 0 {
            preferred_local_port(remote_port)
        } else {
            match system_port() {
                Ok(port) => port,
                Err(error) => {
                    let _ = events.try_send(ForwardEvent::Ended(error));
                    return;
                }
            }
        };
        let spec = forward_spec(local_port, address, remote_port.get());
        let request = ssh::run(
            &mut control_forward_command(target, &lease.socket, "forward", &spec),
            FORWARD_TIMEOUT,
            || lock(slot).stopped,
        );
        match request {
            Ok((status, _)) if status.success() => {
                let _ = events.try_send(ForwardEvent::Listening { local_port });
                active_spec = Some(spec);
                refused = None;
                break;
            }
            Ok((status, _)) => refused = Some(Error::ForwardRefused(status)),
            Err(Error::Ssh(ssh::Error::Cancelled)) => return,
            Err(error) => {
                let _ = events.try_send(ForwardEvent::Ended(error));
                return;
            }
        }
        if lock(slot).stopped {
            return;
        }
        if !lease.master_alive() {
            let _ = events.try_send(ForwardEvent::Ended(Error::Io(
                std::io::ErrorKind::BrokenPipe.into(),
            )));
            return;
        }
    }
    if let Some(error) = refused {
        let _ = events.try_send(ForwardEvent::Ended(error));
        return;
    }
    let Some(spec) = active_spec else {
        return;
    };
    loop {
        if lock(slot).stopped {
            let mut cancel = control_forward_command(target, &lease.socket, "cancel", &spec);
            let _ = ssh::run(&mut cancel, Duration::from_secs(5), || false);
            return;
        }
        if !lease.master_alive() {
            let _ = events.try_send(ForwardEvent::Ended(Error::Io(
                std::io::ErrorKind::BrokenPipe.into(),
            )));
            return;
        }
        thread::sleep(LISTENING_POLL);
    }
}

#[cfg(unix)]
fn run(
    slot: &Mutex<Slot>,
    remote_port: NonZeroU16,
    ready_timeout: Duration,
    master_command: impl FnOnce(&Path) -> Command,
    forward_command: impl Fn(&Path, u16) -> Command,
    events: &mpsc::SyncSender<ForwardEvent>,
) -> Result<()> {
    if lock(slot).stopped {
        return Ok(());
    }
    // Dropped last, after the master that listens in it is reaped.
    let dir = ControlDir::create("herdr-fwd").map_err(Error::ForwardControl)?;
    let socket = dir.socket();
    // Stderr can carry banners or secrets; nothing reads it.
    let child = master_command(&socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(Error::ForwardSpawn)?;
    // A stop that came while spawning is seen by the first check below.
    lock(slot).child = Some(child);
    let ended = supervise(
        slot,
        remote_port,
        ready_timeout,
        &socket,
        forward_command,
        events,
    );
    let child = lock(slot).child.take();
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(error) = ended {
        let _ = events.try_send(ForwardEvent::Ended(error));
    }
    Ok(())
}

/// Waits for the master, asks it for a listener, then watches it. Returns
/// why the forward ended, or `None` once its owner stopped it.
#[cfg(unix)]
fn supervise(
    slot: &Mutex<Slot>,
    remote_port: NonZeroU16,
    ready_timeout: Duration,
    socket: &Path,
    forward_command: impl Fn(&Path, u16) -> Command,
    events: &mpsc::SyncSender<ForwardEvent>,
) -> Option<Error> {
    // The master opens its control socket only once it has authenticated.
    let deadline = Instant::now() + ready_timeout;
    loop {
        match master(slot) {
            Master::Running => {}
            Master::Stopped => return None,
            Master::Ended(error) => return Some(error),
        }
        if socket.exists() {
            break;
        }
        if Instant::now() >= deadline {
            return Some(Error::ForwardTimeout);
        }
        thread::sleep(STARTING_POLL);
    }
    // The preferred port, then one the system picks. Either can be taken by
    // another process first; the master then refuses it rather than this
    // forward reporting someone else's listener.
    let mut refused = None;
    for attempt in 0..2 {
        let local_port = if attempt == 0 {
            preferred_local_port(remote_port)
        } else {
            match system_port() {
                Ok(port) => port,
                Err(error) => return Some(error),
            }
        };
        let request = ssh::run(
            &mut forward_command(socket, local_port),
            FORWARD_TIMEOUT,
            || lock(slot).stopped,
        );
        match request {
            Ok((status, _)) if status.success() => {
                let _ = events.try_send(ForwardEvent::Listening { local_port });
                refused = None;
                break;
            }
            Ok((status, _)) => refused = Some(Error::ForwardRefused(status)),
            Err(Error::Ssh(ssh::Error::Cancelled)) => return None,
            Err(error) => return Some(error),
        }
        match master(slot) {
            Master::Running => {}
            Master::Stopped => return None,
            Master::Ended(error) => return Some(error),
        }
    }
    if refused.is_some() {
        return refused;
    }
    loop {
        match master(slot) {
            Master::Running => thread::sleep(LISTENING_POLL),
            Master::Stopped => return None,
            Master::Ended(error) => return Some(error),
        }
    }
}

/// A loopback port the system considers free right now.
#[cfg(unix)]
fn system_port() -> Result<u16> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(Error::ForwardLocalPort)
}

/// The forward's master: noninteractive like the bridge, its own connection
/// rather than any master of the user's (which would adopt the forward and
/// keep it after this child is killed), and a master only for this forward's
/// private socket. `ExitOnForwardFailure` stays off so a `LocalForward` or
/// `RemoteForward` from the user's config that is busy elsewhere cannot end it.
#[cfg(unix)]
fn master_command(target: &str, socket: &Path) -> Command {
    let mut command = crate::environment::command("ssh");
    // The user's host key choice comes first, so it wins over the default.
    command
        .args(ssh::target_options(target, ssh::HostKeys::of(target)))
        .args([
            "-N",
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "NumberOfPasswordPrompts=0",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ConnectionAttempts=1",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=4",
            "-o",
            "ForwardX11=no",
            "-o",
            "ForwardAgent=no",
            "-o",
            "ExitOnForwardFailure=no",
            "-o",
            "ControlMaster=yes",
            "-o",
            "ControlPersist=no",
            "-o",
        ])
        .arg(control_path(socket))
        .args(["--", target]);
    command
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
