//! The HTTPS port when something else holds it. A daemon that exited on a
//! busy port took this computer off every path, its relays included, and
//! restarting it only met the same port again. Instead the daemon starts
//! anyway, serving phones through its relays, which need no port, and
//! keeps trying the port. A stray remote control daemon of this user's,
//! serving another state directory (a test or a copy run by hand), is
//! asked to exit: it can only be in the way. Anything else is named in
//! `sheprd remote status` and left alone.

use super::listener;
use std::{
    ffi::OsString,
    io,
    net::IpAddr,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::net::TcpListener;

/// How often a held port is tried again.
const RETRY: Duration = Duration::from_secs(10);
/// How soon after asking a stray daemon to exit the port is tried again.
const AFTER_STOP: Duration = Duration::from_secs(1);
/// The names the remote control daemon has shipped under.
const DAEMONS: [&str; 2] = ["sheprd-remote-control", "herdr-remote-control"];

/// The process holding the port, as far as this user may see it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Holder {
    pub(crate) pid: u32,
    pub(crate) start_time: Option<u64>,
    pub(crate) name: String,
    pub(crate) kind: Kind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    /// A remote control daemon serving this same state directory: the one
    /// running, which this copy must not displace.
    Same,
    /// A remote control daemon of this user's serving another state
    /// directory, named here.
    Stray(PathBuf),
    /// Anything else.
    Other,
}

impl Holder {
    /// How `sheprd remote status` and the log name it.
    pub(crate) fn describe(&self) -> String {
        match &self.kind {
            Kind::Stray(state) => format!(
                "PID {} ({}, a stray remote control daemon for {})",
                self.pid,
                self.name,
                state.display()
            ),
            Kind::Same | Kind::Other => format!("PID {} ({})", self.pid, self.name),
        }
    }
}

/// The holder's name, from its command line, and what kind it is.
pub(crate) fn classify(
    cmd: &[OsString],
    cwd: Option<&Path>,
    same_user: bool,
    own_state: &Path,
) -> (String, Kind) {
    let program = cmd.first().map(Path::new);
    let name = program
        .and_then(Path::file_name)
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let daemon = same_user && is_daemon_name(&name) && cmd.get(1).is_some_and(|arg| arg == "serve");
    if !daemon {
        return (name, Kind::Other);
    }
    // A daemon given no state directory serves the default one, which may
    // be this one: never stopped on a guess.
    let Some(state) = state_dir(cmd) else {
        return (name, Kind::Same);
    };
    let Some(resolved) = resolve_holder_state(&state, cwd) else {
        // A relative `--state-dir` without the holder's own working directory
        // cannot be compared safely: never resolve it against this daemon's
        // directory, and neither block startup nor stop it on a guess.
        return (name, Kind::Other);
    };
    let Some(own) = resolve_own_state(own_state) else {
        return (name, Kind::Other);
    };
    if canonical(&resolved) == own {
        (name, Kind::Same)
    } else {
        (name, Kind::Stray(resolved))
    }
}

fn is_daemon_name(name: &str) -> bool {
    let candidate = if cfg!(windows) {
        name.strip_suffix(".exe")
            .or_else(|| name.strip_suffix(".EXE"))
            .unwrap_or(name)
    } else {
        name
    };
    DAEMONS.iter().any(|daemon| {
        if cfg!(windows) {
            candidate.eq_ignore_ascii_case(daemon)
        } else {
            candidate == *daemon
        }
    })
}

/// Resolves the holder's `--state-dir` against its own working directory,
/// returning `None` when a relative path cannot be anchored.
fn resolve_holder_state(state: &Path, cwd: Option<&Path>) -> Option<PathBuf> {
    if state.is_absolute() {
        return Some(state.to_owned());
    }
    cwd.filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(state))
}

/// Resolves this daemon's state directory to an absolute, canonicalized path.
fn resolve_own_state(own_state: &Path) -> Option<PathBuf> {
    if let Ok(path) = own_state.canonicalize() {
        return Some(path);
    }
    if own_state.is_absolute() {
        return Some(normalize(own_state));
    }
    std::env::current_dir()
        .ok()
        .filter(|dir| dir.is_absolute())
        .map(|dir| canonical(&dir.join(own_state)))
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| normalize(path))
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// The `--state-dir` a command line gives, either spelling (last wins).
fn state_dir(cmd: &[OsString]) -> Option<PathBuf> {
    let mut found = None;
    let mut args = cmd.iter().skip(2);
    while let Some(arg) = args.next() {
        if arg == "--state-dir" {
            if let Some(value) = args.next() {
                found = Some(PathBuf::from(value));
            }
        } else if let Some(value) = arg
            .to_str()
            .and_then(|arg| arg.strip_prefix("--state-dir="))
        {
            found = Some(PathBuf::from(value));
        }
    }
    found
}

/// Refreshes `pid` and this process with the fields `classify` and `stop` check.
fn refresh_process(pid: sysinfo::Pid) -> (sysinfo::System, Option<sysinfo::Pid>) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let me = sysinfo::get_current_pid().ok();
    let mut system = System::new();
    let wanted: Vec<_> = std::iter::once(pid).chain(me).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&wanted),
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_cwd(UpdateKind::Always)
            .with_user(UpdateKind::Always),
    );
    (system, me)
}

/// Whether `pid` belongs to this user and is not this process.
fn is_same_user(system: &sysinfo::System, pid: sysinfo::Pid, me: Option<sysinfo::Pid>) -> bool {
    let Some(process) = system.process(pid) else {
        return false;
    };
    let mine = me
        .and_then(|me| system.process(me))
        .and_then(|me| me.user_id());
    Some(pid) != me && mine.is_some() && process.user_id() == mine
}

/// Who holds TCP `port`, when this user may see it. Blocking.
pub(crate) fn holder(port: u16, own_state: &Path) -> Option<Holder> {
    let found = listeners::get_process_by_port(port, listeners::Protocol::TCP).ok()?;
    let pid = sysinfo::Pid::from_u32(found.pid);
    let (system, me) = refresh_process(pid);
    let Some(process) = system.process(pid) else {
        return Some(Holder {
            pid: found.pid,
            start_time: None,
            name: found.name,
            kind: Kind::Other,
        });
    };
    let same_user = is_same_user(&system, pid, me);
    let (name, kind) = classify(process.cmd(), process.cwd(), same_user, own_state);
    let start_time = process.start_time();
    Some(Holder {
        pid: found.pid,
        start_time: (start_time != 0).then_some(start_time),
        name: if name.is_empty() { found.name } else { name },
        kind,
    })
}

/// Whether a refreshed process still matches the stray `holder` we mean to stop.
fn still_same_stray(
    holder: &Holder,
    start_time: u64,
    cmd: &[OsString],
    cwd: Option<&Path>,
    same_user: bool,
    own_state: &Path,
) -> bool {
    if !matches!(holder.kind, Kind::Stray(_)) || start_time == 0 {
        return false;
    }
    if holder.start_time != Some(start_time) {
        return false;
    }
    let (_, kind) = classify(cmd, cwd, same_user, own_state);
    kind == holder.kind
}

/// Asks a stray daemon to exit, as `kill` would, after confirming the PID
/// still belongs to that same stray daemon. Blocking.
fn stop(holder: &Holder, own_state: &Path) -> bool {
    use sysinfo::{Pid, Signal};
    if !matches!(holder.kind, Kind::Stray(_)) || holder.start_time.is_none() {
        return false;
    }
    let pid = Pid::from_u32(holder.pid);
    let (system, me) = refresh_process(pid);
    let Some(process) = system.process(pid) else {
        return false;
    };
    let same_user = is_same_user(&system, pid, me);
    if !still_same_stray(
        holder,
        process.start_time(),
        process.cmd(),
        process.cwd(),
        same_user,
        own_state,
    ) {
        return false;
    }
    process
        .kill_with(Signal::Term)
        .unwrap_or_else(|| process.kill())
}

/// Who holds the port now, for `sheprd remote status`: `None` once this
/// daemon has it.
pub(crate) type Held = Arc<Mutex<Option<String>>>;

/// Takes `bind:port` once it is free, asking a stray daemon holding it to
/// exit, and keeps `held` saying who holds it meanwhile.
pub(super) async fn wait(bind: IpAddr, port: u16, own_state: PathBuf, held: Held) -> TcpListener {
    loop {
        let (wait, holder) = match listener::bind(bind, port) {
            Ok(tcp) => {
                *held.lock().unwrap_or_else(PoisonError::into_inner) = None;
                tracing::info!(port, "took the HTTPS port, now free");
                return tcp;
            }
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                let own = own_state.clone();
                let holder = tokio::task::spawn_blocking(move || holder(port, &own))
                    .await
                    .ok()
                    .flatten();
                let stopped = match &holder {
                    Some(
                        holder @ Holder {
                            kind: Kind::Stray(_),
                            ..
                        },
                    ) => {
                        let (asked, own, named) =
                            (holder.clone(), own_state.clone(), holder.describe());
                        let stopped = tokio::task::spawn_blocking(move || stop(&asked, &own))
                            .await
                            .unwrap_or(false);
                        tracing::warn!(port, holder = %named, stopped, "asked a stray daemon holding the HTTPS port to exit");
                        stopped
                    }
                    _ => false,
                };
                (if stopped { AFTER_STOP } else { RETRY }, holder)
            }
            Err(error) => {
                tracing::warn!(port, %error, "could not take the HTTPS port");
                (RETRY, None)
            }
        };
        *held.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(holder.map_or_else(|| "another process".to_owned(), |holder| holder.describe()));
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
