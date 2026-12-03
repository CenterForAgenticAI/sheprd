//! Spawning and supervising one private foreground SSH `ControlMaster` process
//! and building the `ssh` commands that connect through its control socket.
use super::{Master, POLL, READY_TIMEOUT};
use crate::{
    control_dir::{ControlDir, control_path},
    ssh::{HostKeys, SshFailure, failure},
};
use std::{
    ffi::OsString,
    io,
    os::unix::{fs::FileTypeExt, net::UnixStream},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// How long a stopped master's watchdog may take to end it before it is
/// killed outright.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// How long to wait for the stderr drainer after a failed master exits.
const STDERR_FINISH: Duration = Duration::from_millis(500);
/// How long asking for the user's own master may take; it is local.
const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// Runs the master (`"$@"`) and ends it once this shell's standard input, a
/// pipe from this process, closes; then removes the socket directory `$1`.
/// The pipe is copied to fd 3 first because a background job's own standard
/// input is `/dev/null`. The master gets SIGTERM, which lets it remove its
/// socket, then SIGKILL: `ssh` keeps SIGTERM ignored when it started with it
/// ignored, as a child of a GUI application can, and a shell cannot reset a
/// signal ignored on entry. The watcher inherits that ignored SIGTERM too, so
/// once the master exits on its own the shell stops the watcher with SIGKILL
/// and reaps it: a watcher left behind would wake when the pipe later closes
/// and signal the master's pid, which by then may be another process's. The
/// shell exits with the master's status.
pub(super) const WATCHDOG: &str = r#"dir=$1
shift
exec 3<&0
"$@" </dev/null 3<&- &
master=$!
(
    read -r _ <&3
    kill "$master" 2>/dev/null
    sleep 1
    kill -9 "$master" 2>/dev/null
) &
watcher=$!
exec 3<&-
wait "$master"
status=$?
kill -9 "$watcher" 2>/dev/null
wait "$watcher" 2>/dev/null
rm -f "$dir/c"
rmdir "$dir" 2>/dev/null
exit "$status""#;

/// Why a master could not be started. Logged without stderr text.
#[derive(Debug, thiserror::Error)]
pub(super) enum StartError {
    #[error("could not create the control socket directory")]
    Directory(#[source] io::Error),
    #[error("could not start ssh")]
    Spawn(#[source] io::Error),
    #[error("ssh rejected the master options")]
    Unsupported,
    #[error("ssh refused the master connection ({0})")]
    Refused(SshFailure),
    #[error("ssh was not ready in time")]
    Timeout,
    #[error("the host has a master of the user's own")]
    UserMaster,
}

/// A master's watchdog shell, the pipe that keeps it running, and its socket
/// directory. Dropping it stops the master and reaps it off this thread.
#[derive(Debug)]
pub(super) struct Process {
    pub(super) child: Option<Child>,
    pub(super) stdin: Option<ChildStdin>,
    pub(super) dir: Option<ControlDir>,
}

impl Drop for Process {
    fn drop(&mut self) {
        // Closing the pipe has the watchdog end the master.
        drop(self.stdin.take());
        let (Some(mut child), dir) = (self.child.take(), self.dir.take()) else {
            return;
        };
        // Callers may hold the registry lock, so the wait is never here.
        let reap = move || {
            let deadline = Instant::now() + STOP_GRACE;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                thread::sleep(POLL);
            }
            let _ = child.kill();
            let _ = child.wait();
            drop(dir);
        };
        if let Err(error) = thread::Builder::new()
            .name("herdr-ssh-mux-stop".into())
            .spawn(reap)
        {
            tracing::warn!(category = "ssh_mux", %error, "Cannot reap a stopped SSH master");
        }
    }
}

/// Whether `socket` exists and, when it is a real Unix domain socket, has not
/// refused local connections. Missing or connection-refused sockets identify a
/// stale or ended master so callers never hand out a dead `ControlPath`.
pub(super) fn socket_alive(socket: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(socket) else {
        return false;
    };
    if meta.file_type().is_socket() {
        socket_connect_alive(UnixStream::connect(socket).map(|_| ()))
    } else {
        // Test stand-in scripts create a regular file as the readiness marker.
        true
    }
}

pub(super) fn socket_connect_alive(result: io::Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) => !matches!(
            error.kind(),
            io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
        ),
    }
}

/// Whether a master of the user's own (their `ControlPath`) serves
/// `target` now. The question is local: `ssh -O check` asks the socket.
pub(super) fn user_master_alive(program: &OsString, target: &str, host_keys: HostKeys) -> bool {
    if host_keys != HostKeys::Verify {
        return false;
    }
    let mut check = crate::environment::command(&program.to_string_lossy());
    check.args(["-O", "check", "--", target]);
    let checked = crate::ssh::run(&mut check, CHECK_TIMEOUT, || false);
    matches!(checked, Ok((status, _)) if status.success())
}

/// Whether OpenSSH rejected a master-only option (such as
/// `ForkAfterAuthentication=no` on OpenSSH < 8.7) before dialing.
fn is_unsupported_option(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr)
        .to_ascii_lowercase()
        .contains("bad configuration option")
}

fn launch_poll(elapsed: Duration) -> Duration {
    if elapsed < Duration::from_millis(20) {
        Duration::from_millis(2)
    } else if elapsed < Duration::from_millis(150) {
        Duration::from_millis(5)
    } else if elapsed < Duration::from_secs(1) {
        Duration::from_millis(15)
    } else {
        POLL
    }
}

/// Starts a master and waits until it has authenticated, which is when it
/// creates its control socket. A host with a live master from the user's own
/// config gets none: commands connecting directly ride that one, which may
/// have been authenticated interactively where this master cannot be.
pub(super) fn launch(
    program: &OsString,
    target: &str,
    host_keys: HostKeys,
    check_user_master: bool,
    id: u64,
) -> Result<Master, StartError> {
    if check_user_master
        && !crate::relay_host::is_relay_target(target)
        && user_master_alive(program, target, host_keys)
    {
        return Err(StartError::UserMaster);
    }
    let dir = ControlDir::create("herdr-mux").map_err(StartError::Directory)?;
    let socket = dir.socket();
    let mut command = crate::environment::command("/bin/sh");
    command
        .args(["-c", WATCHDOG, "herdr-ssh-mux"])
        .arg(dir.path())
        .arg(program)
        .args(master_args(target, host_keys, &socket))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        // Piped only to classify startup failures and detect Tailscale banners
        // live; text is never logged or retained.
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(StartError::Spawn)?;
    let stdin = child.stdin.take();
    let stderr = child
        .stderr
        .take()
        .and_then(|err| failure::drain_live(err).ok());
    let started_at = Instant::now();
    let mut master = Master {
        id,
        socket,
        channels: 0,
        stream_channels: 0,
        forwards: 0,
        retired: false,
        last_used: started_at,
        last_verified: started_at,
        process: Process {
            child: Some(child),
            stdin,
            dir: Some(dir),
        },
    };
    let deadline = started_at + READY_TIMEOUT;
    let mut seen_stderr = 0;
    loop {
        if let Some(Ok(Some(status))) = master.process.child.as_mut().map(Child::try_wait) {
            let tail = stderr
                .as_ref()
                .map(|err| err.finished(STDERR_FINISH))
                .unwrap_or_default();
            if is_unsupported_option(&tail) {
                return Err(StartError::Unsupported);
            }
            return Err(StartError::Refused(SshFailure::classify(
                status.code(),
                &tail,
            )));
        }
        if let Some(err) = stderr.as_ref() {
            let total = err.total();
            if total != seen_stderr {
                seen_stderr = total;
                if let Some(check) = failure::waiting_live(err) {
                    return Err(StartError::Refused(SshFailure::Tailscale(check)));
                }
            }
        }
        if socket_alive(&master.socket) {
            let now = Instant::now();
            master.last_used = now;
            master.last_verified = now;
            return Ok(master);
        }
        let now = Instant::now();
        if now >= deadline {
            if let Some(check) = stderr.as_ref().and_then(failure::waiting) {
                return Err(StartError::Refused(SshFailure::Tailscale(check)));
            }
            return Err(StartError::Timeout);
        }
        thread::sleep(launch_poll(now.saturating_duration_since(started_at)));
    }
}

/// The master's own connection policy: noninteractive like the bridge, strict
/// host-key checking unless `host_keys` skips it, a master only for its
/// private socket, and never a background process: the watchdog follows the
/// pid it started, so neither `ControlPersist` nor the user's
/// `ForkAfterAuthentication` may detach it. Compression follows OpenSSH's
/// default (`no`, avoiding zlib latency on fast LAN/Tailscale links) unless
/// the user enabled it in `~/.ssh/config`.
pub(super) fn master_args(target: &str, host_keys: HostKeys, socket: &Path) -> Vec<String> {
    let mut args = vec!["-N".to_owned(), "-T".to_owned()];
    // The relay proxy and host-key choice come first, so they win over defaults.
    args.extend(crate::ssh::target_options(target, host_keys));
    for option in [
        "BatchMode=yes",
        "NumberOfPasswordPrompts=0",
        "StrictHostKeyChecking=yes",
        "ConnectTimeout=10",
        "ConnectionAttempts=1",
        "ServerAliveInterval=15",
        "ServerAliveCountMax=4",
        "ForwardX11=no",
        "ClearAllForwardings=yes",
        "ExitOnForwardFailure=no",
        "ControlMaster=yes",
        "ControlPersist=no",
        "ForkAfterAuthentication=no",
        &control_path(socket),
    ] {
        args.push("-o".to_owned());
        args.push(option.to_owned());
    }
    args.extend(["--".to_owned(), target.to_owned()]);
    args
}

/// `remote_command` on `target` as a channel of the master on `socket`. Its
/// `ControlPath` comes before the shared policy, whose `ControlMaster=no`
/// keeps it a client; OpenSSH keeps the first value it reads.
pub(crate) fn channel_command(
    target: &str,
    host_keys: HostKeys,
    remote_command: &str,
    socket: &Path,
) -> Command {
    let mut command = crate::environment::command("ssh");
    command
        .args(crate::ssh::target_options(target, host_keys))
        .arg("-o")
        .arg(control_path(socket))
        .args(crate::ssh::POLICY)
        .args(["-o", "ClearAllForwardings=yes", "--", target])
        .arg(remote_command);
    command
}
