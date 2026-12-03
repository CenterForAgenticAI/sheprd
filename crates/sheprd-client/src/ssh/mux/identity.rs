//! Canonical SSH master identity, derived from `ssh -G` so different spellings
//! of the same host/account/key share one master while different targets,
//! accounts, keys, proxies, revocation files, or host-key policies remain
//! strictly isolated.
mod stamp;

use self::stamp::{ConfigStamp, RunOutcome, run_ssh_g};
use crate::ssh::HostKeys;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Upper bound on `ssh -v -G` (local config read only, no network I/O).
pub(super) const RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a cached resolution stays valid while watched SSH config files and
/// directories remain unchanged.
const CACHE_TTL: Duration = Duration::from_secs(300);
/// Poll interval for checking cancellation while waiting on an in-flight lookup.
const WAIT_POLL: Duration = Duration::from_millis(25);

/// Effective SSH connection identity that determines whether two commands may
/// safely share one authenticated `ControlMaster` connection.
///
/// Retaining every normalized `ssh -G` option except the command-line `host`
/// spelling makes master sharing fail-closed: identical aliases collapse onto
/// one master while any difference in credentials, proxies, host-key policy,
/// revocations, forwarding, or cryptographic algorithms stays isolated.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Identity {
    pub(super) user: String,
    pub(super) host: String,
    pub(super) port: u16,
    /// Present when any retained option value references `%n` or `%k`, which
    /// OpenSSH expands from the command-line host spelling at connect time.
    pub(super) original_host: Option<String>,
    /// All remaining effective `ssh -G` options (excluding `host`, `user`,
    /// `hostname`, and `port`), preserving order for multi-valued directives.
    pub(super) options: BTreeMap<String, Vec<String>>,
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

/// Result of resolving `(target, host_keys)` within a caller's budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ResolveOutcome {
    Key(Key),
    Cancelled,
    Timeout,
}

#[derive(Debug, Clone)]
struct Cached {
    key: Key,
    resolved_at: Instant,
    config_stamp: Arc<ConfigStamp>,
}

#[derive(Debug, Default)]
struct CacheState {
    entries: HashMap<(String, HostKeys), Cached>,
    in_flight: HashSet<(String, HostKeys)>,
}

/// Single-flight per-process cache of `(target, host_keys) -> Key` so bursts
/// of concurrent commands run `ssh -v -G` once while respecting each caller's
/// deadline and cancellation and invalidating immediately when any consulted
/// SSH config file or directory changes.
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
    pub(super) fn get_or_resolve(
        &self,
        program: &OsStr,
        target: &str,
        host_keys: HostKeys,
        deadline: Instant,
        cancelled: impl Fn() -> bool,
    ) -> ResolveOutcome {
        if cancelled() {
            return ResolveOutcome::Cancelled;
        }
        let cache_key = (target.to_owned(), host_keys);
        loop {
            if cancelled() {
                return ResolveOutcome::Cancelled;
            }
            let cached = {
                let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                let now = Instant::now();
                state
                    .entries
                    .get(&cache_key)
                    .filter(|entry| now.duration_since(entry.resolved_at) < CACHE_TTL)
                    .map(|entry| {
                        (
                            entry.key.clone(),
                            Arc::clone(&entry.config_stamp),
                            entry.resolved_at,
                        )
                    })
            };
            if let Some((key, stamp, _)) = &cached
                && stamp.is_unchanged()
            {
                return ResolveOutcome::Key(key.clone());
            }

            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            if let Some(entry) = state.entries.get(&cache_key)
                && now.duration_since(entry.resolved_at) < CACHE_TTL
                && cached
                    .as_ref()
                    .is_none_or(|(_, _, seen_at)| entry.resolved_at != *seen_at)
            {
                let key = entry.key.clone();
                let stamp = Arc::clone(&entry.config_stamp);
                drop(state);
                if stamp.is_unchanged() {
                    return ResolveOutcome::Key(key);
                }
                continue;
            }
            if state.in_flight.insert(cache_key.clone()) {
                state.entries.remove(&cache_key);
                break;
            }
            let Some(left) = deadline.checked_duration_since(now) else {
                return ResolveOutcome::Timeout;
            };
            let _state = self
                .changed
                .wait_timeout(state, left.min(WAIT_POLL))
                .map_or_else(|error| error.into_inner().0, |(state, _)| state);
        }

        let _guard = InFlightGuard {
            cache: self,
            cache_key: cache_key.clone(),
        };
        let baseline_before = ConfigStamp::capture_baseline();
        let (outcome, stamp) = resolve_with_stamp(program, target, host_keys, deadline, cancelled);
        if let ResolveOutcome::Key(ref key) = outcome
            && let Some(stamp) = stamp
            && baseline_before.is_unchanged()
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.entries.insert(
                cache_key,
                Cached {
                    key: key.clone(),
                    resolved_at: Instant::now(),
                    config_stamp: Arc::new(stamp),
                },
            );
        }
        outcome
    }

    pub(super) fn invalidate(&self, target: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .retain(|(entry_target, _), _| entry_target != target);
    }
}

/// Resolve `target` under `host_keys` with `<program> -v ... -G -- <target>`,
/// bounded by both `RESOLVE_TIMEOUT` and the caller's `deadline`/`cancelled`.
/// Also returns a [`ConfigStamp`] covering every config file and directory
/// OpenSSH reported consulting.
fn resolve_with_stamp(
    program: &OsStr,
    target: &str,
    host_keys: HostKeys,
    deadline: Instant,
    cancelled: impl Fn() -> bool,
) -> (ResolveOutcome, Option<ConfigStamp>) {
    if cancelled() {
        return (ResolveOutcome::Cancelled, None);
    }
    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
        return (ResolveOutcome::Timeout, None);
    };
    let mut command = crate::environment::command(&program.to_string_lossy());
    command
        .arg("-v")
        .args(crate::ssh::target_options(target, host_keys))
        .args(["-G", "--", target]);
    match run_ssh_g(&mut command, remaining.min(RESOLVE_TIMEOUT), &cancelled) {
        RunOutcome::Finished {
            status,
            stdout,
            watched,
        } => {
            let stamp = watched.into_stamp();
            if status.success()
                && let Some(identity) = parse(&stdout, target, host_keys)
            {
                return (
                    ResolveOutcome::Key(Key::Resolved(Arc::new(identity))),
                    stamp,
                );
            }
            (
                ResolveOutcome::Key(Key::Literal {
                    target: target.to_owned(),
                    host_keys,
                }),
                stamp,
            )
        }
        RunOutcome::Cancelled => (ResolveOutcome::Cancelled, None),
        RunOutcome::Timeout if Instant::now() >= deadline => (ResolveOutcome::Timeout, None),
        RunOutcome::Timeout | RunOutcome::Failed => (
            ResolveOutcome::Key(Key::Literal {
                target: target.to_owned(),
                host_keys,
            }),
            Some(ConfigStamp::capture_baseline()),
        ),
    }
}

/// Extract the command-line host spelling OpenSSH substitutes for `%n`
/// (stripping optional `ssh://`, `user@`, and `:port`).
fn original_host_spelling(target: &str) -> &str {
    let authority = target.strip_prefix("ssh://").unwrap_or(target);
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if let Some(rest) = host_port.strip_prefix('[')
        && let Some((ipv6, _)) = rest.split_once(']')
    {
        return ipv6;
    }
    if host_port.matches(':').count() == 1 {
        host_port
            .split_once(':')
            .map_or(host_port, |(host, _)| host)
    } else {
        host_port
    }
}

/// Whether `value` contains an unescaped OpenSSH `%n` or `%k` token that
/// expands from the command-line host spelling rather than canonical `HostName`.
fn uses_original_host_token(value: &str) -> bool {
    let mut bytes = value.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            match bytes.next() {
                Some(b'%') => {}
                Some(b'n' | b'k') => return true,
                _ => {}
            }
        }
    }
    false
}

/// Parse all effective options from `ssh -G` output into a fail-closed
/// connection identity.
pub(super) fn parse(output: &[u8], target: &str, host_keys: HostKeys) -> Option<Identity> {
    let text = std::str::from_utf8(output).ok()?;
    let mut user = None;
    let mut host = None;
    let mut port = None;
    let mut options: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut has_user_control_path = false;
    let mut depends_on_original_host = false;

    for line in text.lines() {
        let Some((raw_key, raw_value)) = line.split_once(' ') else {
            continue;
        };
        let value = raw_value.trim();
        if value.is_empty() {
            continue;
        }
        let key = raw_key.to_ascii_lowercase();
        match key.as_str() {
            // `host` is the command-line alias spelling; it only enters the
            // identity via `original_host` when a retained option uses `%n`/`%k`.
            "host" => continue,
            "user" if user.is_none() => {
                user = Some(value.to_owned());
                continue;
            }
            "hostname" if host.is_none() => {
                host = Some(value.to_ascii_lowercase());
                continue;
            }
            "port" if port.is_none() => {
                port = value.parse::<u16>().ok();
                continue;
            }
            "user" | "hostname" | "port" => continue,
            _ => {}
        }

        if key == "controlpath" && !value.eq_ignore_ascii_case("none") {
            has_user_control_path = true;
        }
        if is_unset_none_option(&key) && value.eq_ignore_ascii_case("none") {
            continue;
        }

        let normalized = if is_boolean_option(&key) {
            value.to_ascii_lowercase()
        } else {
            value.to_owned()
        };
        depends_on_original_host |= uses_original_host_token(&normalized);
        options.entry(key).or_default().push(normalized);
    }

    let original_host = depends_on_original_host.then(|| original_host_spelling(target).to_owned());

    Some(Identity {
        user: user?,
        host: host?,
        port: port?,
        original_host,
        options,
        has_user_control_path,
        host_keys,
    })
}

/// Options where OpenSSH treats an explicit `none` identically to omitting the
/// directive (unlike `identityagent none`, which disables `$SSH_AUTH_SOCK`).
fn is_unset_none_option(key: &str) -> bool {
    matches!(
        key,
        "proxycommand"
            | "proxyjump"
            | "hostkeyalias"
            | "certificatefile"
            | "controlpath"
            | "pkcs11provider"
            | "knownhostscommand"
            | "revokedhostkeys"
            | "bindaddress"
            | "bindinterface"
    )
}

/// Purely boolean `ssh -G` options that never accept filesystem paths or
/// arbitrary strings. Path-valued options (`IdentityFile`, `CertificateFile`,
/// `IdentityAgent`, `ForwardAgent`, `SecurityKeyProvider`, `PKCS11Provider`,
/// etc.) stay byte-exact so case-sensitive paths like `TRUE` vs `true` never
/// collide.
fn is_boolean_option(key: &str) -> bool {
    matches!(
        key,
        "batchmode"
            | "canonicalizefallbacklocal"
            | "canonicalizehostname"
            | "checkhostip"
            | "clearallforwardings"
            | "compression"
            | "enableescapecommandline"
            | "enablesshkeysign"
            | "exitonforwardfailure"
            | "forkafterauthentication"
            | "forwardx11"
            | "forwardx11trusted"
            | "gatewayports"
            | "gssapiauthentication"
            | "gssapidelegatecredentials"
            | "hashknownhosts"
            | "hostbasedauthentication"
            | "identitiesonly"
            | "kbdinteractiveauthentication"
            | "nohostauthenticationforlocalhost"
            | "passwordauthentication"
            | "permitlocalcommand"
            | "proxyusefdpass"
            | "pubkeyauthentication"
            | "stdinnull"
            | "streamlocalbindunlink"
            | "tcpkeepalive"
            | "visualhostkey"
            | "warnweakcrypto"
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
