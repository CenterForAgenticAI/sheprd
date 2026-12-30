//! A description's pictures, read ahead from GitHub alone. Any other host
//! would learn this computer's address from a pull request merely being
//! listed, as a page's tracking pixel would, so those stay links.

use super::{MediaCache, Saved};
use secrecy::ExposeSecret as _;
use sheprd_github::ServerToken;
use std::{io::Cursor, time::Duration};
use url::Url;

const TIMEOUT: Duration = Duration::from_secs(20);
/// The longest address asked.
const MAX_URL: usize = 2048;
const GITHUB: &str = "github.com"; // i18n: data
const RAW: &str = "raw.githubusercontent.com"; // i18n: data

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("the picture could not be read: {0}")]
    Fetch(#[from] Box<ureq::Error>),
    #[error("the picture's address answered with status {0}")]
    Status(u16),
    #[error("the picture moved to an address that is not GitHub's")]
    Moved,
    #[error("the address does not answer with a picture")]
    NotAPicture,
    #[error("the picture is too large to keep")]
    TooLarge,
}

impl Error {
    /// Whether asking again would only fail again. The network, GitHub's
    /// limits, and its own trouble pass.
    pub(super) fn lasting(&self) -> bool {
        match self {
            Self::Fetch(_) => false,
            Self::Status(status) => {
                (400..500).contains(status) && !matches!(status, 403 | 408 | 429)
            }
            Self::Moved | Self::NotAPicture | Self::TooLarge => true,
        }
    }
}

/// What to ask for a picture.
#[derive(Debug, PartialEq)]
pub(super) struct Ask {
    /// Whether the account that reads the pull request signs the request.
    pub(super) signed: bool,
    pub(super) url: Url,
}

/// `text` as a plain HTTPS address.
fn plain(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    let plain = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && text.len() <= MAX_URL;
    plain.then_some(url)
}

/// `text` as an address of a host GitHub serves pictures from.
fn github(text: &str) -> Option<Url> {
    plain(text).filter(|url| {
        url.host_str()
            .is_some_and(|host| host == GITHUB || host.ends_with(".githubusercontent.com"))
    })
}

/// Where `from` says its picture is, when that may be asked. The storage
/// bucket of uploads counts only when github.com itself names it: anyone
/// can register another bucket whose name starts the same.
fn moved(from: &Url, to: &str) -> Option<Url> {
    let url = plain(to)?;
    let host = url.host_str()?;
    let upload = from.host_str() == Some(GITHUB)
        && host.starts_with("github-production-user-asset-")
        && host.ends_with(".s3.amazonaws.com");
    (upload || host.ends_with(".githubusercontent.com")).then_some(url)
}

/// How to read the picture at `src` in a pull request of `repo`; `None`
/// when it is not GitHub's.
pub(super) fn ask(src: &str, repo: &str) -> Option<Ask> {
    let url = github(src)?;
    if url.host_str() != Some(GITHUB) {
        // Only the pull request's own repository is read as its reader: the
        // text may name any other to have it asked for.
        let signed = url.host_str() == Some(RAW) && in_repo(url.path(), repo);
        return Some(Ask { signed, url });
    }
    let path: Vec<&str> = url.path().trim_start_matches('/').splitn(4, '/').collect();
    match path[..] {
        // The page of a file, or its raw redirect: asked where it is kept.
        [owner, name, "raw" | "blob", rest] => {
            let raw = Url::parse(&format!("https://{RAW}/{owner}/{name}/{rest}")).ok()?;
            Some(Ask {
                signed: in_repo(raw.path(), repo),
                url: raw,
            })
        }
        ["user-attachments", "assets", ..] => Some(Ask { signed: true, url }),
        _ => None,
    }
}

fn in_repo(path: &str, repo: &str) -> bool {
    path.trim_start_matches('/')
        .get(..repo.len() + 1)
        .is_some_and(|start| start.ends_with('/') && start[..repo.len()].eq_ignore_ascii_case(repo))
}

/// Reads the picture `ask` names into `cache`. Blocks, so it runs on the
/// background executor.
pub(super) fn picture(ask: &Ask, token: &ServerToken, cache: &MediaCache) -> Result<Saved, Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        // Followed by hand, so the token never reaches a second host.
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let mut request = agent.get(ask.url.as_str());
    if ask.signed {
        request = request.header(
            "Authorization",                                   // i18n: data
            format!("Bearer {}", token.token.expose_secret()), // i18n: data
        );
    }
    let mut response = request.call().map_err(Box::new)?;
    if response.status().is_redirection() {
        let next = response
            .headers()
            .get("location")
            .and_then(|to| to.to_str().ok())
            .and_then(|to| moved(&ask.url, to))
            .ok_or(Error::Moved)?;
        response = agent.get(next.as_str()).call().map_err(Box::new)?;
    }
    if !response.status().is_success() {
        return Err(Error::Status(response.status().as_u16()));
    }
    let limit = sheprd_chat_protocol::MAX_IMAGE_DATA as u64;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => Error::TooLarge,
            error => Error::Fetch(Box::new(error)),
        })?;
    keep(&bytes, cache)
}

/// Keeps `bytes` when they are a picture the app draws.
pub(super) fn keep(bytes: &[u8], cache: &MediaCache) -> Result<Saved, Error> {
    let format = image::guess_format(bytes).map_err(|_| Error::NotAPicture)?;
    if !matches!(
        format,
        image::ImageFormat::Gif
            | image::ImageFormat::Jpeg
            | image::ImageFormat::Png
            | image::ImageFormat::WebP
    ) {
        return Err(Error::NotAPicture);
    }
    let (width, height) = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| Error::NotAPicture)?;
    if width == 0 || height == 0 {
        return Err(Error::NotAPicture);
    }
    let media_id = sheprd_chat_protocol::sha256_hex(bytes);
    if !cache.put(&media_id, bytes) {
        return Err(Error::TooLarge);
    }
    Ok(Saved {
        height,
        media_id,
        width,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
