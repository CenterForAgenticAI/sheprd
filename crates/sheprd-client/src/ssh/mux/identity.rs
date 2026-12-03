//! Canonical SSH master identity, derived from `ssh -G` so different spellings
//! of the same host/account/key share one master while different targets,
//! accounts, keys, proxies, or host-key policies remain strictly isolated.
use crate::ssh::HostKeys;
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

/// How long `ssh -G` (local config read only, no network I/O) may take.
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a cached resolution stays valid while `~/.ssh/config` is unchanged.
const CACHE_TTL: Duration = Duration::from_secs(300);

/// Effective SSH connection identity that determines whether two commands may
/// safely share one authenticated `ControlMaster` connection.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Identity {
    pub(super) user: String,
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) identity_files: Vec<String>,
    pub(super) identities_only: Option<String>,
    pub(super) identity_agent: Option<String>,
    pub(super) certificate_files: Vec<String>,
    pub(super) security_key_provider: Option<String>,
    pub(super) pkcs11_provider: Option<String>,
    pub(super) proxy_command: Option<String>,
    pub(super) proxy_jump: Option<String>,
    pub(super) forward_agent: Option<String>,
    pub(super) host_key_alias: Option<String>,
    pub(super) user_known_hosts_file: Option<String>,
    pub(super) global_known_hosts_file: Option<String>,
    /// Whether the user's SSH config specifies a non-`none` `ControlPath`.
    /// When false, `ssh -O check` cannot find a user master and is skipped.
    pub(super) has_user_control_path: bool,
    pub(super) host_keys: HostKeys,
}

/// Registry key for one shared SSH master.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Resolved(Arc<Identity>),
    /// Fallback when `ssh -G` is unavailable or returns unparseable output.
    Literal {
        target: String,
        host_keys: HostKeys,
    },
}

impl Key {
    /// Whether `ssh -G` reported a configured user `ControlPath` (`None` when
    /// config resolution fell back to a literal target).
    pub(super) fn has_user_control_path(&self) -> Option<bool> {
        match self {
            Self::Resolved(identity) => Some(identity.has_user_control_path),
            Self::Literal { .. } => None,
        }
    }
}

#[derive(Debug, Clone)]
struct Cached {
    key: Key,
    resolved_at: Instant,
    config_stamp: Option<SystemTime>,
}

#[derive(Debug, Default)]
struct CacheState {
    entries: HashMap<(String, HostKeys), Cached>,
    in_flight: HashSet<(String, HostKeys)>,
}

/// Single-flight per-process cache of `(target, host_keys) -> Key` so bursts
/// of concurrent commands run `ssh -G` once instead of once per thread.
#[derive(Debug, Default)]
pub(super) struct Cache {
    state: Mutex<CacheState>,
    changed: Condvar,
}

struct InFlightGuard<'a> {
    cache: &'a Cache,
    cache_key: (String, HostKeys),
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        let mut state = self
            .cache
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.in_flight.remove(&self.cache_key);
        self.cache.changed.notify_all();
    }
}

impl Cache {
    pub(super) fn get_or_resolve(&self, program: &OsStr, target: &str, host_keys: HostKeys) -> Key {
        let cache_key = (target.to_owned(), host_keys);
        let stamp = ssh_config_mtime();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let now = Instant::now();
            if let Some(entry) = state.entries.get(&cache_key)
                && now.duration_since(entry.resolved_at) < CACHE_TTL
                && entry.config_stamp == stamp
            {
                return entry.key.clone();
            }
            if state.in_flight.insert(cache_key.clone()) {
                break;
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        drop(state);

        let _guard = InFlightGuard {
            cache: self,
            cache_key: cache_key.clone(),
        };
        let key = resolve(program, target, host_keys);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.entries.insert(
            cache_key,
            Cached {
                key: key.clone(),
                resolved_at: Instant::now(),
                config_stamp: stamp,
            },
        );
        key
    }

    pub(super) fn invalidate(&self, target: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .retain(|(entry_target, _), _| entry_target != target);
    }
}

fn ssh_config_mtime() -> Option<SystemTime> {
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home).join(".ssh").join("config");
    std::fs::metadata(path).ok()?.modified().ok()
}

/// Resolve `target` under `host_keys` with `<program> ... -G -- <target>`.
pub(super) fn resolve(program: &OsStr, target: &str, host_keys: HostKeys) -> Key {
    let mut command = crate::environment::command(&program.to_string_lossy());
    command
        .args(crate::ssh::target_options(target, host_keys))
        .args(["-G", "--", target]);
    if let Ok((status, output)) = crate::ssh::run(&mut command, RESOLVE_TIMEOUT, || false)
        && status.success()
        && let Some(identity) = parse(&output, host_keys)
    {
        return Key::Resolved(Arc::new(identity));
    }
    Key::Literal {
        target: target.to_owned(),
        host_keys,
    }
}

/// Parse the fields from `ssh -G` output that define connection identity.
pub(super) fn parse(output: &[u8], host_keys: HostKeys) -> Option<Identity> {
    let text = std::str::from_utf8(output).ok()?;
    let mut user = None;
    let mut host = None;
    let mut port = None;
    let mut identity_files = Vec::new();
    let mut identities_only = None;
    let mut identity_agent = None;
    let mut certificate_files = Vec::new();
    let mut security_key_provider = None;
    let mut pkcs11_provider = None;
    let mut proxy_command = None;
    let mut proxy_jump = None;
    let mut forward_agent = None;
    let mut host_key_alias = None;
    let mut user_known_hosts_file = None;
    let mut global_known_hosts_file = None;
    let mut has_user_control_path = false;

    for line in text.lines() {
        let Some((key, raw_value)) = line.split_once(' ') else {
            continue;
        };
        let value = raw_value.trim();
        if value.is_empty() {
            continue;
        }
        match key {
            "user" if user.is_none() => user = Some(value.to_owned()),
            "hostname" if host.is_none() => host = Some(value.to_ascii_lowercase()),
            "port" if port.is_none() => port = value.parse::<u16>().ok(),
            "identityfile" => identity_files.push(value.to_owned()),
            "identitiesonly" if identities_only.is_none() => {
                identities_only = Some(value.to_ascii_lowercase());
            }
            "identityagent" if identity_agent.is_none() => {
                identity_agent = Some(value.to_owned());
            }
            "certificatefile" if !value.eq_ignore_ascii_case("none") => {
                certificate_files.push(value.to_owned());
            }
            "securitykeyprovider" if security_key_provider.is_none() => {
                security_key_provider = Some(value.to_owned());
            }
            "pkcs11provider" if pkcs11_provider.is_none() => {
                pkcs11_provider = non_none(value);
            }
            "proxycommand" if proxy_command.is_none() => {
                proxy_command = non_none(value);
            }
            "proxyjump" if proxy_jump.is_none() => {
                proxy_jump = non_none(value);
            }
            "forwardagent" if forward_agent.is_none() => {
                forward_agent = Some(value.to_owned());
            }
            "hostkeyalias" if host_key_alias.is_none() => {
                host_key_alias = non_none(value);
            }
            "userknownhostsfile" if user_known_hosts_file.is_none() => {
                user_known_hosts_file = Some(value.to_owned());
            }
            "globalknownhostsfile" if global_known_hosts_file.is_none() => {
                global_known_hosts_file = Some(value.to_owned());
            }
            "controlpath" if !value.eq_ignore_ascii_case("none") => {
                has_user_control_path = true;
            }
            _ => {}
        }
    }

    Some(Identity {
        user: user?,
        host: host?,
        port: port?,
        identity_files,
        identities_only,
        identity_agent,
        certificate_files,
        security_key_provider,
        pkcs11_provider,
        proxy_command,
        proxy_jump,
        forward_agent,
        host_key_alias,
        user_known_hosts_file,
        global_known_hosts_file,
        has_user_control_path,
        host_keys,
    })
}

fn non_none(value: &str) -> Option<String> {
    if value.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(value.to_owned())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
