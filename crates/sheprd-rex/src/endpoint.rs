//! Endpoint discovery and URI parsing for local and remote `rex-server`
//! instances (`REX_SERVER`, local Unix sockets, loopback TCP, and `ssh://`).
//!
//! Plaintext TCP connections are restricted to loopback addresses by default so
//! terminal keystrokes and data tickets are not exposed over untrusted networks
//! unless the caller explicitly opts in (for example, over a trusted overlay
//! such as Tailscale). Remote hosts should otherwise forward the server's Unix
//! socket over SSH.

use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// Environment variable honored by `rex` and community clients.
pub const SERVER_ENV: &str = "REX_SERVER";

/// Where a `rex-server` listens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// Local Unix domain socket (macOS, Linux, FreeBSD), verified to belong to
    /// the current user.
    Unix(PathBuf),
    /// Direct TCP endpoint. Plaintext `ws://` connections are restricted to
    /// loopback addresses unless `allow_insecure_remote` is explicitly enabled.
    Tcp {
        /// Bare hostname or unbracketed IP address (e.g. `127.0.0.1`, `::1`).
        host: String,
        port: u16,
        /// Whether non-loopback plaintext TCP is explicitly permitted.
        allow_insecure_remote: bool,
    },
    /// Remote host reached by forwarding its `rex-server` socket over SSH.
    Ssh {
        target: String,
        remote_socket: Option<PathBuf>,
    },
}

impl Endpoint {
    /// Constructs a loopback-restricted TCP endpoint (use
    /// [`Self::with_insecure_remote`] to opt into plaintext non-loopback TCP).
    pub fn tcp(host: impl Into<String>, port: u16) -> Self {
        let host = host.into();
        let bare = host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(&host)
            .to_owned();
        Self::Tcp {
            host: bare,
            port,
            allow_insecure_remote: false,
        }
    }

    /// Explicitly permits plaintext `ws://` connections to non-loopback hosts
    /// (for example over a pre-encrypted Tailscale or WireGuard link).
    pub fn with_insecure_remote(mut self) -> Self {
        if let Self::Tcp {
            allow_insecure_remote,
            ..
        } = &mut self
        {
            *allow_insecure_remote = true;
        }
        self
    }

    /// Parses a `REX_SERVER` value or explicit endpoint URI:
    /// - `/path/to/server.sock` or `unix:///path/to/server.sock`
    /// - `tcp://host:port`, `http://host:port`, `ws://host:port`, or `host:port`
    ///   (including bracketed IPv6 such as `[::1]:7297` or `ws://[::1]:80`)
    /// - `ssh://[user@]host[:port][/remote/socket]`
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(Error::Endpoint("empty endpoint".into()));
        }
        if let Some(path) = trimmed.strip_prefix("unix://") {
            if path.is_empty() {
                return Err(Error::Endpoint("empty unix socket path".into()));
            }
            return Ok(Self::Unix(PathBuf::from(path)));
        }
        if trimmed.starts_with('/') {
            return Ok(Self::Unix(PathBuf::from(trimmed)));
        }
        if let Some(rest) = trimmed.strip_prefix("ssh://") {
            if rest.is_empty() {
                return Err(Error::Endpoint("empty ssh target".into()));
            }
            let (target, remote_socket) = match rest.find('/') {
                Some(idx) => (&rest[..idx], Some(PathBuf::from(&rest[idx..]))),
                None => (rest, None),
            };
            if target.is_empty() {
                return Err(Error::Endpoint("missing ssh host".into()));
            }
            return Ok(Self::Ssh {
                target: target.to_owned(),
                remote_socket,
            });
        }
        // Normalize bare `host:port` to `tcp://` (no known default port), so
        // `host:80` succeeds while bare `host` without a port is rejected.
        let normalized = if trimmed.contains("://") {
            trimmed.to_owned()
        } else {
            format!("tcp://{trimmed}")
        };
        let parsed = url::Url::parse(&normalized)
            .map_err(|err| Error::Endpoint(format!("invalid URL: {err}")))?;
        match parsed.scheme() {
            "tcp" => {
                let host = bare_host(&parsed)?;
                let port = parsed
                    .port()
                    .ok_or_else(|| Error::Endpoint("missing port".into()))?;
                Ok(Self::tcp(host, port))
            }
            "http" | "ws" => {
                let host = bare_host(&parsed)?;
                let port = parsed
                    .port_or_known_default()
                    .ok_or_else(|| Error::Endpoint("missing port".into()))?;
                Ok(Self::tcp(host, port))
            }
            other => Err(Error::Endpoint(format!("unsupported scheme `{other}`"))),
        }
    }

    /// Discovers a local `rex-server` from `REX_SERVER` or well-known per-user
    /// socket paths. On Unix, only Unix sockets owned by the current effective
    /// UID are accepted (never world-writable `/tmp` fallbacks).
    pub fn discover() -> Option<Self> {
        if let Ok(env) = std::env::var(SERVER_ENV)
            && !env.trim().is_empty()
        {
            return Self::parse(&env).ok();
        }
        for path in candidate_socket_paths() {
            if is_owned_unix_socket(&path) {
                return Some(Self::Unix(path));
            }
        }
        None
    }

    /// Builds the `ws://` request URI used in the WebSocket HTTP upgrade.
    pub(crate) fn ws_uri(&self, path: &str, query: Option<&str>) -> String {
        let authority = match self {
            Self::Unix(_) | Self::Ssh { .. } => "localhost".to_owned(),
            Self::Tcp { host, port, .. } => {
                if host.contains(':') {
                    format!("[{host}]:{port}")
                } else {
                    format!("{host}:{port}")
                }
            }
        };
        match query {
            Some(q) if !q.is_empty() => format!("ws://{authority}{path}?{q}"),
            _ => format!("ws://{authority}{path}"),
        }
    }
}

fn bare_host(parsed: &url::Url) -> Result<String> {
    let host = parsed
        .host_str()
        .ok_or_else(|| Error::Endpoint("missing host".into()))?;
    Ok(host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
        .to_owned())
}

fn candidate_socket_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime.is_empty()
    {
        paths.push(PathBuf::from(&runtime).join("rex").join("server.sock"));
        paths.push(PathBuf::from(runtime).join("rex.sock"));
    }
    if let Ok(state) = std::env::var("XDG_STATE_HOME")
        && !state.is_empty()
    {
        paths.push(PathBuf::from(state).join("rex").join("server.sock"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        let home = PathBuf::from(home);
        paths.push(home.join(".local/state/rex/server.sock"));
        paths.push(home.join("Library/Application Support/com.superlogical.rex/server.sock"));
    }
    paths
}

/// Checks that `path` is a real Unix domain socket (not a symlink) owned by
/// the current effective UID.
#[cfg(unix)]
pub(crate) fn is_owned_unix_socket(path: &Path) -> bool {
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    meta.file_type().is_socket() && meta.uid() == nix::unistd::geteuid().as_raw()
}

#[cfg(not(unix))]
pub(crate) fn is_owned_unix_socket(_path: &Path) -> bool {
    false
}
