//! Endpoint discovery and URI parsing for local and remote `rex-server`
//! instances (`REX_SERVER`, local Unix sockets, TCP/Tailscale, and `ssh://`).

use crate::{Error, Result};
use std::path::PathBuf;

/// Environment variable honored by `rex` and community clients.
pub const SERVER_ENV: &str = "REX_SERVER";

/// Where a `rex-server` listens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// Local Unix domain socket (macOS, Linux, FreeBSD).
    Unix(PathBuf),
    /// Direct TCP endpoint (localhost, LAN, or Tailscale node).
    Tcp { host: String, port: u16 },
    /// Remote host reached by forwarding its `rex-server` socket over SSH.
    Ssh {
        target: String,
        remote_socket: Option<PathBuf>,
    },
}

impl Endpoint {
    /// Parses a `REX_SERVER` value or explicit endpoint URI:
    /// - `/path/to/server.sock` or `unix:///path/to/server.sock`
    /// - `tcp://host:port`, `http://host:port`, `ws://host:port`, or `host:port`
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
        let normalized = if trimmed.contains("://") {
            trimmed.to_owned()
        } else {
            format!("ws://{trimmed}")
        };
        let parsed = url::Url::parse(&normalized)
            .map_err(|err| Error::Endpoint(format!("invalid URL: {err}")))?;
        match parsed.scheme() {
            "tcp" | "http" | "ws" => {
                let host = parsed
                    .host_str()
                    .ok_or_else(|| Error::Endpoint("missing host".into()))?
                    .to_owned();
                let port = parsed
                    .port()
                    .ok_or_else(|| Error::Endpoint("missing port".into()))?;
                Ok(Self::Tcp { host, port })
            }
            other => Err(Error::Endpoint(format!("unsupported scheme `{other}`"))),
        }
    }

    /// Discovers a local `rex-server` from `REX_SERVER` or well-known socket
    /// paths. Performs only `stat` checks on local paths.
    pub fn discover() -> Option<Self> {
        if let Ok(env) = std::env::var(SERVER_ENV)
            && !env.trim().is_empty()
        {
            return Self::parse(&env).ok();
        }
        for path in candidate_socket_paths() {
            if path.exists() {
                return Some(Self::Unix(path));
            }
        }
        None
    }

    /// Builds the `ws://` request URI used in the WebSocket HTTP upgrade.
    pub(crate) fn ws_uri(&self, path: &str, query: Option<&str>) -> String {
        let authority = match self {
            Self::Unix(_) | Self::Ssh { .. } => "localhost".to_owned(),
            Self::Tcp { host, port } => {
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
    paths.push(std::env::temp_dir().join("rex.sock"));
    paths
}
