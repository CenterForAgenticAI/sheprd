//! Process-wide in-process HTTP transport and read-only `.git` lookup for
//! demo mode, replacing `ureq` calls and `gh`/`git` subprocesses so demo mode
//! opens no network sockets and spawns no child processes.

use crate::{Error, Result, Server};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

/// HTTP verb for an in-process [`Transport`] request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportMethod {
    Get,
    Post,
    Put,
}

/// One GitHub API request routed through an installed [`Transport`].
pub struct TransportRequest<'a> {
    pub method: TransportMethod,
    pub server: &'a Server,
    /// Path relative to the server's REST root (e.g. `"/user"`, `"/repos/..."`),
    /// or `"/graphql"` for GraphQL POSTs.
    pub path: &'a str,
    pub body: Option<&'a Value>,
}

/// Response returned by an installed [`Transport`].
pub struct TransportResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl TransportResponse {
    pub fn json(status: u16, value: &Value) -> Self {
        Self {
            status,
            headers: vec![
                ("content-type".to_owned(), "application/json".to_owned()),
                ("x-ratelimit-limit".to_owned(), "5000".to_owned()),
                ("x-ratelimit-remaining".to_owned(), "4950".to_owned()),
            ],
            body: serde_json::to_vec(value).unwrap_or_default(),
        }
    }

    pub fn text(status: u16, text: impl Into<String>) -> Self {
        Self {
            status,
            headers: vec![("content-type".to_owned(), "text/plain".to_owned())],
            body: text.into().into_bytes(),
        }
    }

    pub(crate) fn header_map(&self) -> ureq::http::HeaderMap {
        let mut map = ureq::http::HeaderMap::new();
        for (name, value) in &self.headers {
            if let (Ok(name), Ok(value)) = (
                ureq::http::header::HeaderName::from_bytes(name.as_bytes()),
                ureq::http::HeaderValue::from_str(value),
            ) {
                map.append(name, value);
            }
        }
        map
    }
}

/// Process-wide in-process GitHub transport.
pub trait Transport: Send + Sync {
    fn send(&self, request: TransportRequest<'_>) -> Result<TransportResponse>;
}

static TRANSPORT: OnceLock<Arc<dyn Transport>> = OnceLock::new();

/// Installs the process-wide in-process transport (demo mode). Once set,
/// every GitHub API call in this process answers through it instead of opening
/// network sockets or spawning `gh`.
pub fn install_transport(transport: Arc<dyn Transport>) {
    let _ = TRANSPORT.set(transport);
}

pub(crate) fn transport() -> Option<&'static Arc<dyn Transport>> {
    TRANSPORT.get()
}

pub fn installed() -> bool {
    TRANSPORT.get().is_some()
}

pub(crate) fn parse_response<T: DeserializeOwned>(
    context: &'static str,
    reply: &TransportResponse,
) -> Result<T> {
    let status = reply.status;
    if !(200..=299).contains(&status) {
        let headers = reply.header_map();
        crate::log::http(context, status, &headers);
        return Err(match status {
            401 => Error::Authentication,
            403 if !sheprd_updater::quota_exhausted(&headers) => Error::Forbidden,
            403 | 429 => Error::RateLimit {
                reset: sheprd_updater::rate_limit_reset(&headers, chrono::Utc::now()),
            },
            status => Error::Status(status),
        });
    }
    serde_json::from_slice(&reply.body).map_err(Error::json)
}

/// Pure-filesystem fallback for the read-only `git` queries `pull_request`
/// runs when an in-process transport is installed (demo mode seals `git`).
pub(crate) fn local_git(checkout: &str, args: &[&str]) -> Result<String> {
    let found = find_git(Path::new(checkout)).ok_or(crate::pull_request::Error::Checkout)?;
    match args {
        ["rev-parse", "--path-format=absolute", "--git-common-dir"] => {
            Ok(found.common_dir.to_string_lossy().into_owned())
        }
        ["rev-parse", "--show-toplevel"] => Ok(found.toplevel.to_string_lossy().into_owned()),
        ["symbolic-ref", "--quiet", "--short", "HEAD"] => {
            let head = std::fs::read_to_string(found.git_dir.join("HEAD"))
                .map_err(|_| crate::pull_request::Error::Checkout)?;
            head.trim()
                .strip_prefix("ref: refs/heads/")
                .map(str::to_owned)
                .ok_or_else(|| crate::pull_request::Error::Checkout.into())
        }
        ["config", "--get", key] => read_git_config(&found.common_dir, key)
            .ok_or_else(|| crate::pull_request::Error::Checkout.into()),
        ["config", "--default", default, "--get", key] => {
            Ok(read_git_config(&found.common_dir, key).unwrap_or_else(|| (*default).to_owned()))
        }
        _ => Err(crate::pull_request::Error::Checkout.into()),
    }
}

struct GitDirs {
    toplevel: PathBuf,
    git_dir: PathBuf,
    common_dir: PathBuf,
}

fn find_git(start: &Path) -> Option<GitDirs> {
    let mut dir = start;
    loop {
        let dot_git = dir.join(".git");
        if dot_git.is_dir() {
            let toplevel = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
            let git_dir = dot_git.canonicalize().unwrap_or(dot_git);
            return Some(GitDirs {
                toplevel,
                common_dir: git_dir.clone(),
                git_dir,
            });
        }
        if dot_git.is_file() {
            let content = std::fs::read_to_string(&dot_git).ok()?;
            let raw = content.trim().strip_prefix("gitdir:")?.trim();
            let git_dir = resolve_relative(dir, Path::new(raw));
            let common_dir = std::fs::read_to_string(git_dir.join("commondir"))
                .ok()
                .map(|c| resolve_relative(&git_dir, Path::new(c.trim())))
                .unwrap_or_else(|| git_dir.clone());
            let toplevel = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
            return Some(GitDirs {
                toplevel,
                git_dir,
                common_dir,
            });
        }
        dir = dir.parent()?;
    }
}

fn resolve_relative(base: &Path, target: &Path) -> PathBuf {
    let joined = if target.is_absolute() {
        target.to_path_buf()
    } else {
        base.join(target)
    };
    joined.canonicalize().unwrap_or(joined)
}

/// Reads a single `section[.subsection].key` entry from `<common_dir>/config`.
fn read_git_config(common_dir: &Path, full_key: &str) -> Option<String> {
    let text = std::fs::read_to_string(common_dir.join("config")).ok()?;
    let (wanted_section, wanted_sub, wanted_key) = parse_config_key(full_key)?;
    let mut section = String::new();
    let mut subsection: Option<String> = None;
    let mut found = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let header = header.trim();
            if let Some((sec, rest)) = header.split_once(char::is_whitespace) {
                section = sec.to_ascii_lowercase();
                let sub = rest.trim().trim_matches('"');
                subsection = Some(sub.to_owned());
            } else {
                section = header.to_ascii_lowercase();
                subsection = None;
            }
            continue;
        }
        if section == wanted_section
            && subsection.as_deref() == wanted_sub
            && let Some((k, v)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case(wanted_key)
        {
            found = Some(v.trim().trim_matches('"').to_owned());
        }
    }
    found
}

fn parse_config_key(full_key: &str) -> Option<(String, Option<&str>, &str)> {
    let first = full_key.find('.')?;
    let last = full_key.rfind('.')?;
    let section = full_key[..first].to_ascii_lowercase();
    let key = &full_key[last + 1..];
    let sub = (first != last).then(|| &full_key[first + 1..last]);
    Some((section, sub, key))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn local_git_reads_head_and_remote_without_spawning_git() {
        let dir = tempfile::tempdir().unwrap();
        let dot_git = dir.path().join(".git");
        std::fs::create_dir_all(&dot_git).unwrap();
        std::fs::write(dot_git.join("HEAD"), "ref: refs/heads/feat/demo\n").unwrap();
        std::fs::write(
            dot_git.join("config"),
            "[remote \"origin\"]\n\turl = https://github.com/acme/acme-api.git\n",
        )
        .unwrap();
        let checkout = dir.path().to_str().unwrap();
        assert_eq!(
            local_git(checkout, &["symbolic-ref", "--quiet", "--short", "HEAD"]).unwrap(),
            "feat/demo"
        );
        assert_eq!(
            local_git(checkout, &["config", "--get", "remote.origin.url"]).unwrap(),
            "https://github.com/acme/acme-api.git"
        );
        assert_eq!(
            local_git(
                checkout,
                &["config", "--default", "", "--get", "remote.upstream.url"]
            )
            .unwrap(),
            ""
        );
    }
}
