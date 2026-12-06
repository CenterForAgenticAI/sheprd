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
    ffi::{OsStr, OsString},
    io,
    net::IpAddr,
    path::{Path, PathBuf},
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
pub(crate) fn classify(cmd: &[OsString], same_user: bool, own_state: &Path) -> (String, Kind) {
    let program = cmd.first().map(Path::new);
    let name = program
        .and_then(Path::file_name)
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let daemon = same_user
        && DAEMONS
            .iter()
            .any(|daemon| OsStr::new(daemon) == name.as_str())
        && cmd.iter().skip(1).any(|arg| arg == "serve");
    if !daemon {
        return (name, Kind::Other);
    }
    // A daemon given no state directory serves the default one, which may
    // be this one: never stopped on a guess.
    let Some(state) = state_dir(cmd) else {
        return (name, Kind::Same);
    };
    let same = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    if same(&state) == same(own_state) {
        (name, Kind::Same)
    } else {
        (name, Kind::Stray(state))
    }
}

/// The `--state-dir` a command line gives, either spelling.
fn state_dir(cmd: &[OsString]) -> Option<PathBuf> {
    let mut args = cmd.iter();
    while let Some(arg) = args.next() {
        if arg == "--state-dir" {
            return args.next().map(PathBuf::from);
        }
        if let Some(value) = arg
            .to_str()
            .and_then(|arg| arg.strip_prefix("--state-dir="))
        {
            return Some(PathBuf::from(value));
        }
    }
    None
}

/// Who holds TCP `port`, when this user may see it. Blocking.
pub(crate) fn holder(port: u16, own_state: &Path) -> Option<Holder> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let found = listeners::get_process_by_port(port, listeners::Protocol::TCP).ok()?;
    let pid = Pid::from_u32(found.pid);
    let me = sysinfo::get_current_pid().ok();
    let mut system = System::new();
    let wanted: Vec<Pid> = std::iter::once(pid).chain(me).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&wanted),
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_user(UpdateKind::Always),
    );
    let Some(process) = system.process(pid) else {
        return Some(Holder {
            pid: found.pid,
            name: found.name,
            kind: Kind::Other,
        });
    };
    let mine = me
        .and_then(|me| system.process(me))
        .and_then(|me| me.user_id());
    let same_user = Some(pid) != me && mine.is_some() && process.user_id() == mine;
    let (name, kind) = classify(process.cmd(), same_user, own_state);
    Some(Holder {
        pid: found.pid,
        name: if name.is_empty() { found.name } else { name },
        kind,
    })
}

/// Asks a stray daemon to exit, as `kill` would. Blocking.
fn stop(holder: &Holder) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System};
    let pid = Pid::from_u32(holder.pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    system.process(pid).is_some_and(|process| {
        process
            .kill_with(Signal::Term)
            .unwrap_or_else(|| process.kill())
    })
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
                        let (asked, named) = (holder.clone(), holder.describe());
                        let stopped = tokio::task::spawn_blocking(move || stop(&asked))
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
