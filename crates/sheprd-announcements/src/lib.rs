//! Messages for every Sheprd user, published as one static file on
//! sheprd.org so the maintainer can tell everyone something without a
//! release: [`URL`].
//!
//! ```json
//! {
//!   "kind": "sheprd-announcements",
//!   "version": 1,
//!   "serial": 1797000000,
//!   "expires": 1828536000,
//!   "messages": [
//!     { "id": "2026-12-09-old-builds", "published": 1796900000, "level": "critical",
//!       "title": "Old builds can't update themselves",
//!       "body": "Download the latest installer from sheprd.org.",
//!       "link": { "label": "Download", "url": "https://sheprd.org/" },
//!       "platforms": ["windows"], "max_version": "20261102.2" }
//!   ]
//! }
//! ```
//!
//! A client shows one message at most: the newest one meant for its
//! platform and version that has been published and has not expired
//! ([`Announcements::current`]). Closing it keeps its place in that order
//! ([`Closed`]), so neither it nor any older message shows again, even after
//! it expires or leaves the file; only a newer one shows. An empty `messages` list is valid and shows nothing.
//!
//! Clients take the file only when it is signed ([`Announcements::verify`])
//! by one of the relay list's two signers, over the exact bytes served, and
//! not expired or older than the file they kept. Whoever controls it puts
//! words and a link in front of every user, which is a phishing channel
//! unless only a signer can. The `kind` inside the signed bytes keeps a
//! relay list's signature from passing as an announcement's.
//!
//! The parser is strict on what it shows (bounded size, count, and text;
//! `https` links to Sheprd's own hosts) and lenient on what it skips:
//! unknown fields, platforms, and levels leave older clients working when
//! the file grows.

mod error;
mod version;

pub use error::{Error, Result};
pub use version::Version;

use serde::Deserialize;
use sheprd_relay_directory::signed::{self, Signatures, Signer};

/// Where the announcements are published. Compiled in, so nothing a client
/// receives can point it elsewhere.
pub const URL: &str = "https://sheprd.org/announcements.json";
/// The maintainer's detached OpenPGP signature, beside the file.
pub const OPENPGP_URL: &str = "https://sheprd.org/announcements.json.asc";
/// The site workflow's raw Ed25519 signature, beside the file.
pub const ED25519_URL: &str = "https://sheprd.org/announcements.json.sig";
/// The largest signature file a client reads.
pub const MAX_SIGNATURE: usize = signed::MAX_SIGNATURE;
/// What the file names itself, inside the signed bytes.
pub const KIND: &str = "sheprd-announcements";
/// The format this client reads.
pub const FORMAT: u32 = 1;
/// The largest file a client accepts.
pub const MAX_BYTES: usize = 64 * 1024;
/// The most messages a file may hold.
pub const MAX_MESSAGES: usize = 32;
/// The longest title, in characters.
pub const MAX_TITLE: usize = 120;
/// The longest body, in characters.
pub const MAX_BODY: usize = 600;
/// The longest link label, in characters.
pub const MAX_LABEL: usize = 40;
/// The longest id.
pub const MAX_ID: usize = 64;
/// The longest link.
const MAX_URL: usize = 512;

/// How much a message matters, which sets its color and glyph.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Critical,
}

impl Level {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "info" => Some(Self::Info),
            "warning" => Some(Self::Warning),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }
}

/// Where a client runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Macos,
    Windows,
    Linux,
    Ios,
    Android,
}

impl Platform {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "macos" => Some(Self::Macos),
            "windows" => Some(Self::Windows),
            "linux" => Some(Self::Linux),
            "ios" => Some(Self::Ios),
            "android" => Some(Self::Android),
            _ => None,
        }
    }

    /// The desktop platform this binary was built for, if it is one.
    #[must_use]
    pub const fn desktop() -> Option<Self> {
        if cfg!(target_os = "macos") {
            Some(Self::Macos)
        } else if cfg!(target_os = "windows") {
            Some(Self::Windows)
        } else if cfg!(target_os = "linux") {
            Some(Self::Linux)
        } else {
            None
        }
    }
}

/// A message's link: a short label and an `https` address on a Sheprd host.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// One message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Message {
    /// What a client keeps when the message is closed.
    pub id: String,
    /// When it starts showing, in Unix seconds: the newest wins.
    pub published: u64,
    /// When it stops showing, in Unix seconds, if it does.
    pub expires: Option<u64>,
    pub level: Level,
    pub title: String,
    pub body: String,
    pub link: Option<Link>,
    /// The platforms it is for; `None` is every platform.
    pub platforms: Option<Vec<Platform>>,
    /// The oldest version it is for, inclusive.
    pub min_version: Option<Version>,
    /// The newest version it is for, inclusive.
    pub max_version: Option<Version>,
}

/// Where the newest message a client closed sits in the order messages
/// show in: a client shows only messages after it. Keeping the place rather
/// than the id means an older message never takes a closed one's place,
/// even once the closed one expires or leaves the file.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Deserialize, serde::Serialize)]
pub struct Closed {
    /// The closed message's `published`; compared first.
    pub published: u64,
    /// The closed message's id, which breaks ties.
    pub id: String,
}

/// Who is asking: a client shows only messages meant for it.
#[derive(Clone, Copy, Debug)]
pub struct Client<'a> {
    pub platform: Platform,
    /// Its version, such as `20261209.1`. A version that does not read as
    /// one matches only messages that name no version range.
    pub version: &'a str,
}

impl Message {
    /// Its place in the order messages show in, kept when it is closed.
    #[must_use]
    pub fn closed(&self) -> Closed {
        Closed {
            published: self.published,
            id: self.id.clone(),
        }
    }

    /// Whether it comes after `closed`, the newest message a client closed.
    #[must_use]
    pub fn after(&self, closed: Option<&Closed>) -> bool {
        closed.is_none_or(|closed| {
            (self.published, self.id.as_str()) > (closed.published, closed.id.as_str())
        })
    }

    /// When it stops showing: its own expiry or the file's, whichever is
    /// first.
    #[must_use]
    pub fn hides_at(&self, file_expires: u64) -> u64 {
        self.expires
            .map_or(file_expires, |expires| expires.min(file_expires))
    }

    /// Whether the message is meant for `client` and showing at `now`.
    #[must_use]
    pub fn shows_for(&self, client: Client<'_>, now: u64) -> bool {
        let platform = self
            .platforms
            .as_ref()
            .is_none_or(|platforms| platforms.contains(&client.platform));
        let ranged = self.min_version.is_some() || self.max_version.is_some();
        let version = !ranged
            || Version::parse(client.version).is_some_and(|version| {
                self.min_version.as_ref().is_none_or(|min| version >= *min)
                    && self.max_version.as_ref().is_none_or(|max| version <= *max)
            });
        platform
            && version
            && self.published <= now
            && self.expires.is_none_or(|expires| now < expires)
    }
}

/// The messages a file holds, with its stamp.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Announcements {
    /// Which file this is: a client refuses one older than the file it
    /// kept, so an old signed file cannot be replayed.
    pub serial: u64,
    /// When the whole file stops being taken, in Unix seconds.
    pub expires: u64,
    pub messages: Vec<Message>,
}

/// A file a signer vouched for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signed {
    pub announcements: Announcements,
    pub signer: Signer,
}

#[derive(Deserialize)]
struct Raw {
    kind: String,
    version: u32,
    serial: u64,
    expires: u64,
    messages: Vec<RawMessage>,
}

#[derive(Deserialize)]
struct RawMessage {
    id: String,
    published: u64,
    #[serde(default)]
    expires: Option<u64>,
    level: String,
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    link: Option<RawLink>,
    #[serde(default)]
    platforms: Option<Vec<String>>,
    #[serde(default)]
    min_version: Option<String>,
    #[serde(default)]
    max_version: Option<String>,
}

#[derive(Deserialize)]
struct RawLink {
    label: String,
    url: String,
}

impl Announcements {
    /// Reads the file from `bytes`, as served at [`URL`], without checking
    /// who signed it.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        let raw: Raw = serde_json::from_slice(bytes).map_err(|_| Error::Json)?;
        if raw.kind != KIND {
            return Err(Error::Kind);
        }
        if raw.version != FORMAT {
            return Err(Error::FormatVersion {
                version: raw.version,
            });
        }
        if raw.messages.len() > MAX_MESSAGES {
            return Err(Error::TooMany);
        }
        let mut messages = Vec::with_capacity(raw.messages.len());
        for (index, raw) in raw.messages.into_iter().enumerate() {
            messages.extend(message(index, raw)?);
        }
        Ok(Self {
            serial: raw.serial,
            expires: raw.expires,
            messages,
        })
    }

    /// Reads `bytes` as served at [`URL`], taking them only when a signer
    /// vouched for those exact bytes, the file has not expired at `now`
    /// (Unix seconds), and it is no older than the file a client kept,
    /// whose serial is `kept`.
    pub fn verify(
        bytes: &[u8],
        signatures: Signatures<'_>,
        now: u64,
        kept: Option<u64>,
    ) -> Result<Signed> {
        Self::vouched(bytes, signed::signer(bytes, signatures, now), now, kept)
    }

    /// [`Self::verify`] once the signer, if any, is known.
    fn vouched(
        bytes: &[u8],
        signer: Option<Signer>,
        now: u64,
        kept: Option<u64>,
    ) -> Result<Signed> {
        let signer = signer.ok_or(Error::Unsigned)?;
        let announcements = Self::parse(bytes)?;
        if announcements.expires <= now {
            return Err(Error::Expired {
                expires: announcements.expires,
            });
        }
        if let Some(kept) = kept.filter(|kept| announcements.serial < *kept) {
            return Err(Error::Stale {
                serial: announcements.serial,
                kept,
            });
        }
        Ok(Signed {
            announcements,
            signer,
        })
    }

    /// The message `client` shows at `now`: the newest one meant for it,
    /// when it comes after `closed`, the newest message the client closed.
    /// An older message never takes a closed one's place.
    #[must_use]
    pub fn current(
        &self,
        client: Client<'_>,
        now: u64,
        closed: Option<&Closed>,
    ) -> Option<&Message> {
        self.messages
            .iter()
            .filter(|message| message.shows_for(client, now))
            .max_by(|a, b| (a.published, &a.id).cmp(&(b.published, &b.id)))
            .filter(|message| message.after(closed))
    }
}

/// A message to show, or `None` for one this client cannot show: a level
/// it does not know.
fn message(index: usize, raw: RawMessage) -> Result<Option<Message>> {
    let Some(level) = Level::parse(&raw.level) else {
        return Ok(None);
    };
    let id = raw.id;
    if id.is_empty()
        || id.len() > MAX_ID
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(Error::Id { index });
    }
    let link = raw
        .link
        .map(|link| {
            Ok::<_, Error>(Link {
                label: text(&link.label, MAX_LABEL, false).ok_or(Error::Text {
                    index,
                    field: "link label",
                })?,
                url: allowed_link(&link.url)
                    .then_some(link.url)
                    .ok_or(Error::Link { index })?,
            })
        })
        .transpose()?;
    let version = |text: Option<String>, field| {
        text.map(|text| Version::parse(&text).ok_or(Error::Version { index, field }))
            .transpose()
    };
    Ok(Some(Message {
        id,
        published: raw.published,
        expires: raw.expires,
        level,
        title: text(&raw.title, MAX_TITLE, false).ok_or(Error::Text {
            index,
            field: "title",
        })?,
        body: if raw.body.trim().is_empty() {
            String::new()
        } else {
            text(&raw.body, MAX_BODY, true).ok_or(Error::Text {
                index,
                field: "body",
            })?
        },
        link,
        platforms: raw.platforms.map(|names| {
            names
                .iter()
                .filter_map(|name| Platform::parse(name))
                .collect()
        }),
        min_version: version(raw.min_version, "min_version")?,
        max_version: version(raw.max_version, "max_version")?,
    }))
}

/// `text` trimmed, if it is not blank, at most `limit` characters, and
/// printable; a body may hold line breaks.
fn text(text: &str, limit: usize, lines: bool) -> Option<String> {
    let text = text.trim();
    let printable = text
        .chars()
        .all(|c| !c.is_control() || (lines && c == '\n'));
    (!text.is_empty() && text.chars().count() <= limit && printable).then(|| text.to_owned())
}

/// Whether `url` is `https` on sheprd.org, one of its subdomains, or
/// Sheprd's GitHub organization: a signed message still never sends a user
/// anywhere else.
#[must_use]
pub fn allowed_link(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if url.len() > MAX_URL || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    let host = host.to_ascii_lowercase();
    match host.as_str() {
        "sheprd.org" => true,
        "github.com" => github_path(path),
        _ => host.strip_suffix(".sheprd.org").is_some_and(|label| {
            !label.is_empty()
                && label.split('.').all(|part| {
                    !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        }),
    }
}

/// Whether `path` stays inside Sheprd's GitHub organization once a browser
/// resolves it: under `/sheprd-labs/`, with no `..` or `.` segment, no
/// backslash, and no percent escape that could hide either.
fn github_path(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let Some(rest) = path.strip_prefix("/sheprd-labs/") else {
        return false;
    };
    !rest.contains(['\\', '%'])
        && rest
            .split('/')
            .all(|segment| segment != "." && segment != "..")
}

#[cfg(test)]
mod tests;
