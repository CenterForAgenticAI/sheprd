//! Canonical SSH master identity, derived from `ssh -G` so different spellings
//! of the same host/account/key share one master while different targets,
//! accounts, keys, proxies, revocation files, or host-key policies remain
//! strictly isolated.
mod stamp;

use self::stamp::{ConfigStamp, RunOutcome, run_ssh_g};
use crate::ssh::HostKeys;
use std::{
    collections::{HashMap, HashSet},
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
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Identity {
    pub(super) user: String,
    pub(super) host: String,
    pub(super) port: u16,
    /// Present when any token-bearing option (such as `ProxyCommand`,
    /// `ProxyJump`, `IdentityFile`, `CertificateFile`, `IdentityAgent`,
    /// known-hosts files, or `RevokedHostKeys`) references `%n` or `%k`, which
    /// OpenSSH expands from the command-line host spelling at connect time.
    pub(super) original_host: Option<String>,
    pub(super) identity_files: Vec<String>,
    pub(super) identities_only: Option<String>,
    pub(super) identity_agent: Option<String>,
    pub(super) certificate_files: Vec<String>,
    pub(super) security_key_provider: Option<String>,
    pub(super) pkcs11_provider: Option<String>,
    pub(super) pubkey_authentication: Option<String>,
    pub(super) pubkey_accepted_algorithms: Option<String>,
    pub(super) gssapi_authentication: Option<String>,
    pub(super) hostbased_authentication: Option<String>,
    pub(super) proxy_command: Option<String>,
    pub(super) proxy_jump: Option<String>,
    pub(super) bind_address: Option<String>,
    pub(super) bind_interface: Option<String>,
    pub(super) forward_agent: Option<String>,
    pub(super) host_key_alias: Option<String>,
    pub(super) user_known_hosts_file: Option<String>,
    pub(super) global_known_hosts_file: Option<String>,
    pub(super) known_hosts_command: Option<String>,
    pub(super) revoked_host_keys: Option<String>,
    pub(super) verify_host_key_dns: Option<String>,
    pub(super) no_host_authentication_for_localhost: Option<String>,
    pub(super) check_host_ip: Option<String>,
    pub(super) host_key_algorithms: Option<String>,
    pub(super) ca_signature_algorithms: Option<String>,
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

/// Parse the fields from `ssh -G` output that define connection identity.
pub(super) fn parse(output: &[u8], target: &str, host_keys: HostKeys) -> Option<Identity> {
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
    let mut pubkey_authentication = None;
    let mut pubkey_accepted_algorithms = None;
    let mut gssapi_authentication = None;
    let mut hostbased_authentication = None;
    let mut proxy_command = None;
    let mut proxy_jump = None;
    let mut bind_address = None;
    let mut bind_interface = None;
    let mut forward_agent = None;
    let mut host_key_alias = None;
    let mut user_known_hosts_file = None;
    let mut global_known_hosts_file = None;
    let mut known_hosts_command = None;
    let mut revoked_host_keys = None;
    let mut verify_host_key_dns = None;
    let mut no_host_authentication_for_localhost = None;
    let mut check_host_ip = None;
    let mut host_key_algorithms = None;
    let mut ca_signature_algorithms = None;
    let mut has_user_control_path = false;
    let mut depends_on_original_host = false;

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
            "identityfile" => {
                depends_on_original_host |= uses_original_host_token(value);
                identity_files.push(value.to_owned());
            }
            "identitiesonly" if identities_only.is_none() => {
                identities_only = Some(value.to_ascii_lowercase());
            }
            "identityagent" if identity_agent.is_none() => {
                depends_on_original_host |= uses_original_host_token(value);
                identity_agent = Some(value.to_owned());
            }
            "certificatefile" if !value.eq_ignore_ascii_case("none") => {
                depends_on_original_host |= uses_original_host_token(value);
                certificate_files.push(value.to_owned());
            }
            "securitykeyprovider" if security_key_provider.is_none() => {
                security_key_provider = Some(value.to_owned());
            }
            "pkcs11provider" if pkcs11_provider.is_none() => {
                pkcs11_provider = non_none(value);
            }
            "pubkeyauthentication" if pubkey_authentication.is_none() => {
                pubkey_authentication = Some(value.to_ascii_lowercase());
            }
            "pubkeyacceptedalgorithms" if pubkey_accepted_algorithms.is_none() => {
                pubkey_accepted_algorithms = Some(value.to_owned());
            }
            "gssapiauthentication" if gssapi_authentication.is_none() => {
                gssapi_authentication = Some(value.to_ascii_lowercase());
            }
            "hostbasedauthentication" if hostbased_authentication.is_none() => {
                hostbased_authentication = Some(value.to_ascii_lowercase());
            }
            "proxycommand" if proxy_command.is_none() => {
                if let Some(proxy) = non_none(value) {
                    depends_on_original_host |= uses_original_host_token(&proxy);
                    proxy_command = Some(proxy);
                }
            }
            "proxyjump" if proxy_jump.is_none() => {
                if let Some(jump) = non_none(value) {
                    depends_on_original_host |= uses_original_host_token(&jump);
                    proxy_jump = Some(jump);
                }
            }
            "bindaddress" if bind_address.is_none() => {
                bind_address = non_none(value);
            }
            "bindinterface" if bind_interface.is_none() => {
                bind_interface = non_none(value);
            }
            "forwardagent" if forward_agent.is_none() => {
                depends_on_original_host |= uses_original_host_token(value);
                forward_agent = Some(value.to_owned());
            }
            "hostkeyalias" if host_key_alias.is_none() => {
                host_key_alias = non_none(value);
            }
            "userknownhostsfile" if user_known_hosts_file.is_none() => {
                depends_on_original_host |= uses_original_host_token(value);
                user_known_hosts_file = Some(value.to_owned());
            }
            "globalknownhostsfile" if global_known_hosts_file.is_none() => {
                depends_on_original_host |= uses_original_host_token(value);
                global_known_hosts_file = Some(value.to_owned());
            }
            "knownhostscommand" if known_hosts_command.is_none() => {
                if let Some(cmd) = non_none(value) {
                    depends_on_original_host |= uses_original_host_token(&cmd);
                    known_hosts_command = Some(cmd);
                }
            }
            "revokedhostkeys" if revoked_host_keys.is_none() => {
                if let Some(revoked) = non_none(value) {
                    depends_on_original_host |= uses_original_host_token(&revoked);
                    revoked_host_keys = Some(revoked);
                }
            }
            "verifyhostkeydns" if verify_host_key_dns.is_none() => {
                verify_host_key_dns = Some(value.to_ascii_lowercase());
            }
            "nohostauthenticationforlocalhost"
                if no_host_authentication_for_localhost.is_none() =>
            {
                no_host_authentication_for_localhost = Some(value.to_ascii_lowercase());
            }
            "checkhostip" if check_host_ip.is_none() => {
                check_host_ip = Some(value.to_ascii_lowercase());
            }
            "hostkeyalgorithms" if host_key_algorithms.is_none() => {
                host_key_algorithms = Some(value.to_owned());
            }
            "casignaturealgorithms" if ca_signature_algorithms.is_none() => {
                ca_signature_algorithms = Some(value.to_owned());
            }
            "controlpath" if !value.eq_ignore_ascii_case("none") => {
                depends_on_original_host |= uses_original_host_token(value);
                has_user_control_path = true;
            }
            _ => {}
        }
    }

    let original_host = depends_on_original_host.then(|| original_host_spelling(target).to_owned());

    Some(Identity {
        user: user?,
        host: host?,
        port: port?,
        original_host,
        identity_files,
        identities_only,
        identity_agent,
        certificate_files,
        security_key_provider,
        pkcs11_provider,
        pubkey_authentication,
        pubkey_accepted_algorithms,
        gssapi_authentication,
        hostbased_authentication,
        proxy_command,
        proxy_jump,
        bind_address,
        bind_interface,
        forward_agent,
        host_key_alias,
        user_known_hosts_file,
        global_known_hosts_file,
        known_hosts_command,
        revoked_host_keys,
        verify_host_key_dns,
        no_host_authentication_for_localhost,
        check_host_ip,
        host_key_algorithms,
        ca_signature_algorithms,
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
