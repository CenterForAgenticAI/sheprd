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
/// without a password.
pub(super) const REMEMBER: &str = "remember";
const PKEXEC: &str = "/usr/bin/pkexec";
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
    let deadline = Instant::now() + AUTHORIZE_LIMIT;
    let mut credential = credentials.recv_timeout(FIRST_PASSWORD).ok();
    let mut prompted = false;
    loop {
        if let Some(sent) = credential.take() {
            if sent.remember {
                remember(stage)?;
            }
            progress(Progress::Approve);
            match watch(sudo(stage), Some(&sent.password), None, None, progress)? {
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
                    progress(Progress::Rejected);
                }
                // Neither is asked for without a prompt to stop.
                Ended::Interrupted(_) | Ended::TimedOut => {
                    return Err(Error::PackageAuthorization);
                }
            }
        } else if !prompted {
            prompted = true;
            if !Path::new(PKEXEC).is_file() {
                return Err(Error::MissingPolicyKit);
            }
            progress(Progress::Approve);
            match watch(
                pkexec(stage),
                None,
                Some(credentials),
                Some(deadline),
                progress,
            )? {
                Ended::Exited { status, detail, .. } => {
                    return super::transaction_result(status, detail);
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
                // Fails only once the prompt runs as root: then it goes on.
                if child.kill().is_ok() {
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
