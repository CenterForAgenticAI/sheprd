//! How the install helper gets root for the package transaction: the
//! system authentication prompt (`pkexec`), or `sudo` with a password sent
//! from another Sheprd when no one is at this computer's screen.
//!
//! The wait is bounded. Until the root helper prints [`Progress::Authorized`]
//! nothing has run as root, so a prompt no one answered in
//! [`AUTHORIZE_LIMIT`], or one a sent password replaces, is stopped. Once
//! `pkexec` runs as root it can no longer be signalled by this user, and a
//! transaction is never interrupted.

use super::{Error, Progress, Result, SYSTEM_EXECUTABLE, helper::ROOT_FLAG};
use crate::authorize::Credential;
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// How long the install waits for someone to authorize it.
pub(super) const AUTHORIZE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// How long a password the app wrote as the helper started may take to be
/// read, before the system prompt is shown instead.
const FIRST_PASSWORD: Duration = Duration::from_millis(250);
/// The file in the stage that asks the root helper to allow later updates
/// without a password. Only the `sudo` attempt whose password came with that
/// choice may leave it: it is gone before anything else can be authorized.
pub(super) const REMEMBER: &str = "remember";
const PKEXEC: &str = "/usr/bin/pkexec";
/// `pkexec`'s exit when its authentication dialog was dismissed.
const DISMISSED: i32 = 126;
const SUDO: &str = "/usr/bin/sudo";

/// Credentials the app writes on this helper's stdin, as they come.
pub(super) fn credentials() -> Receiver<Credential> {
    let (sender, receiver) = mpsc::sync_channel(2);
    thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        while let Some(credential) = Credential::read(&mut stdin) {
            if sender.send(credential).is_err() {
                break;
            }
        }
    });
    receiver
}

/// Runs the root helper on `stage`, authorized one way or the other.
pub(super) fn elevate(
    stage: &Path,
    credentials: &Receiver<Credential>,
    progress: &mut impl FnMut(Progress),
) -> Result<()> {
    // Without PolicyKit, or a desktop agent to ask (exit 127), a headless
    // machine still takes a password sent to it.
    let prompt = || Path::new(PKEXEC).is_file().then(|| pkexec(stage));
    elevate_with(stage, credentials, || sudo(stage), prompt, progress)
}

/// [`elevate`] through these commands: `sudo` with a sent password, and the
/// system `prompt`, if there is one.
fn elevate_with(
    stage: &Path,
    credentials: &Receiver<Credential>,
    sudo: impl Fn() -> Command,
    prompt: impl Fn() -> Option<Command>,
    progress: &mut impl FnMut(Progress),
) -> Result<()> {
    let deadline = Instant::now() + AUTHORIZE_LIMIT;
    let mut credential = credentials.recv_timeout(FIRST_PASSWORD).ok();
    let mut prompted = false;
    loop {
        if let Some(sent) = credential.take() {
            if sent.remember {
                remember(stage)?;
            } else {
                forget(stage)?;
            }
            progress(Progress::Approve);
            match watch(sudo(), Some(&sent.password), None, None, progress)? {
                Ended::Exited {
                    status,
                    detail,
                    authorized,
                } => {
                    if status.success() {
                        return Ok(());
                    }
                    if authorized || !rejected(&detail) {
                        return Err(Error::PackageFailed { status, detail });
                    }
                    forget(stage)?;
                    progress(Progress::Rejected);
                }
                // Neither is asked for without a prompt to stop.
                Ended::Interrupted(_) | Ended::TimedOut => {
                    return Err(Error::PackageAuthorization);
                }
            }
        } else if !prompted {
            prompted = true;
            progress(Progress::Approve);
            let Some(prompt) = prompt() else {
                continue;
            };
            // Whoever answers it was not asked about later updates.
            forget(stage)?;
            match watch(prompt, None, Some(credentials), Some(deadline), progress)? {
                Ended::Exited {
                    status,
                    detail,
                    authorized,
                } => {
                    // 126: the person at this screen dismissed the prompt.
                    if authorized || status.success() || status.code() == Some(DISMISSED) {
                        return super::transaction_result(status, detail);
                    }
                }
                Ended::Interrupted(sent) => credential = Some(sent),
                Ended::TimedOut => return Err(Error::AuthorizationTimeout),
            }
        } else {
            let left = deadline.saturating_duration_since(Instant::now());
            match credentials.recv_timeout(left) {
                Ok(sent) => credential = Some(sent),
                Err(RecvTimeoutError::Timeout) => return Err(Error::AuthorizationTimeout),
                // The app is gone: no one can send another.
                Err(RecvTimeoutError::Disconnected) => return Err(Error::PackageAuthorization),
            }
        }
    }
}

fn pkexec(stage: &Path) -> Command {
    super::helper::authorization_command(stage)
}

/// `-S` reads the password from stdin, `-k` never reuses an earlier
/// authentication, and the empty prompt keeps it out of the output.
pub(super) fn sudo(stage: &Path) -> Command {
    let mut command = sheprd_client::new_command(SUDO);
    command
        .args(["-S", "-k", "-p", "", "--", SYSTEM_EXECUTABLE, ROOT_FLAG])
        .arg(stage)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LC_ALL", "C")
        .current_dir("/");
    command
}

/// Whether `sudo` refused the password, rather than the install failing.
/// `LC_ALL=C` keeps its words English.
fn rejected(detail: &str) -> bool {
    detail.contains("password") || detail.starts_with("Sorry")
}

/// Takes back [`remember`].
fn forget(stage: &Path) -> Result<()> {
    match std::fs::remove_file(stage.join(REMEMBER)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Stops `child` while it is still the authentication prompt, never once
/// it became the root helper. Frozen first, so it cannot become that
/// between the look and the kill. Whether it was stopped.
fn stop_prompt(child: &mut std::process::Child, prompt: &str) -> bool {
    use rustix::process::{Pid, Signal, kill_process};
    let pid = Pid::from_child(child);
    if kill_process(pid, Signal::STOP).is_err() {
        return false;
    }
    let name =
        std::fs::read_to_string(format!("/proc/{}/comm", pid.as_raw_nonzero())).unwrap_or_default();
    if name.trim_end() == prompt {
        let _ = kill_process(pid, Signal::KILL);
        true
    } else {
        let _ = kill_process(pid, Signal::CONT);
        false
    }
}

/// Asks the root helper to allow later updates without a password.
fn remember(stage: &Path) -> Result<()> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(stage.join(REMEMBER))
    {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[derive(Debug)]
enum Ended {
    Exited {
        status: ExitStatus,
        detail: String,
        /// The root helper started.
        authorized: bool,
    },
    /// A password came while the prompt still waited; the prompt is gone.
    Interrupted(Credential),
    /// No one answered the prompt in time; it is gone.
    TimedOut,
}

/// Runs `command`, passing its lines on, until it exits, or until
/// `interrupt` brings a password or `deadline` passes before the root
/// helper started.
fn watch(
    mut command: Command,
    password: Option<&Zeroizing<String>>,
    interrupt: Option<&Receiver<Credential>>,
    deadline: Option<Instant>,
    progress: &mut impl FnMut(Progress),
) -> Result<Ended> {
    let program = PathBuf::from(command.get_program());
    // What the prompt's process is called until it runs the root helper.
    let prompt: String = program
        .file_name()
        .map(|name| name.to_string_lossy().chars().take(15).collect())
        .unwrap_or_default();
    let mut child = command
        .stdin(if password.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::PackageCommand { program, source })?;
    if let (Some(password), Some(mut stdin)) = (password, child.stdin.take()) {
        let mut line = Zeroizing::new(Vec::with_capacity(password.len() + 1));
        line.extend_from_slice(password.as_bytes());
        line.push(b'\n');
        // A sudo that asks for nothing exits without reading it.
        let _ = stdin.write_all(&line);
    }
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.wait();
        return Err(Error::MissingValidationPipes);
    };
    let (sender, receiver) = mpsc::sync_channel(8);
    for mut pipe in [Box::new(stdout) as Box<dyn Read + Send>, Box::new(stderr)] {
        let sender = sender.clone();
        thread::spawn(move || {
            let mut buffer = [0; 1024];
            while let Ok(count) = pipe.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                let _ = sender.send(buffer[..count].to_vec());
            }
        });
    }
    drop(sender);
    let marker = Progress::Authorized.to_string();
    let mut authorized = false;
    let mut killable = true;
    let mut detail = String::new();
    let mut exited = None;
    loop {
        if exited.is_none() {
            exited = child.try_wait()?.map(|status| (status, Instant::now()));
        }
        if let Some((status, at)) = exited
            && at.elapsed() >= Duration::from_secs(2)
        {
            return Ok(Ended::Exited {
                status,
                detail,
                authorized,
            });
        }
        if exited.is_none() && !authorized && killable {
            let sent = interrupt.and_then(|receiver| receiver.try_recv().ok());
            if sent.is_some() || deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                // Never once the prompt became the root helper: then it goes on.
                if stop_prompt(&mut child, &prompt) {
                    let status = child.wait()?;
                    if status.success() {
                        return Ok(Ended::Exited {
                            status,
                            detail,
                            authorized: true,
                        });
                    }
                    return Ok(match sent {
                        Some(sent) => Ended::Interrupted(sent),
                        None => Ended::TimedOut,
                    });
                }
                killable = false;
            }
        }
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(bytes) => {
                let text: String = String::from_utf8_lossy(&bytes)
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .collect();
                for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                    if line == marker {
                        authorized = true;
                        progress(Progress::Authorized);
                    } else {
                        detail = line.chars().take(240).collect();
                    }
                }
                if let Some(line) = text
                    .lines()
                    .rev()
                    .map(str::trim)
                    .find(|line| !line.is_empty() && *line != marker)
                {
                    progress(Progress::Package(line.chars().take(240).collect()));
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                let status = match exited {
                    Some((status, _)) => status,
                    None => child.wait()?,
                };
                return Ok(Ended::Exited {
                    status,
                    detail,
                    authorized,
                });
            }
            Err(RecvTimeoutError::Timeout) => (),
        }
    }
}

#[cfg(test)]
mod tests;
