//! What the library keeps of one thing sent in a chat.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The most characters a title or detail keeps.
pub const MAX_TITLE: usize = 300;
/// The longest address kept, in bytes.
pub(crate) const MAX_URL: usize = 2048;
/// The longest name, path, or other short field kept, in bytes.
pub(crate) const MAX_FIELD: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A picture or a video.
    Media,
    /// A web page the agent wrote, shown live in the chat.
    Mockup,
    File,
    Link,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Media, Self::Mockup, Self::File, Self::Link];

    pub fn name(self) -> &'static str {
        match self {
            Self::Media => "media",
            Self::Mockup => "mockup",
            Self::File => "file",
            Self::Link => "link",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    User,
    Agent,
}

impl Author {
    pub fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Agent => "agent",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [Self::User, Self::Agent]
            .into_iter()
            .find(|author| author.name() == name)
    }
}

/// The computer an item was sent on. The id is the one Traces gives it.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct Host {
    pub id: String,
    pub label: String,
}

/// The chat an item was sent in.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// The agent's name, such as `claude`.
    #[serde(default)]
    pub agent: String,
    /// The chat's title: its first prompt.
    #[serde(default)]
    pub chat: String,
    /// The transcript entry it is, or came with.
    #[serde(default)]
    pub entry: u64,
    /// The pane the chat ran in, which may be gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The chat's thread, or its agent's session without one.
    #[serde(default)]
    pub session: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: Uuid,
    pub kind: Kind,
    pub author: Author,
    /// When it was sent (Unix milliseconds).
    pub at: i64,
    /// The caption's first line, the link's text, or the page's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The caption's other lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The file's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Where its host read it from, which may have changed or gone since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The content's SHA-256, in hexadecimal, when its host read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    /// Grows each time its own host changes it: of two computers' copies of
    /// an item, the higher is the newer.
    #[serde(default)]
    pub version: i64,
    /// Whether its own host still keeps a copy of it.
    #[serde(default)]
    pub kept: bool,
    #[serde(default)]
    pub has_thumb: bool,
    pub host: Host,
    #[serde(flatten)]
    pub source: Source,
    /// How many times the same link was sent, over the chats asked about.
    #[serde(default = "one")]
    pub shared: u32,
}

fn one() -> u32 {
    1
}

impl Item {
    /// What to call it: its caption, else its file name, else its address.
    pub fn label(&self) -> &str {
        [&self.title, &self.name, &self.url]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .find(|text| !text.is_empty())
            .unwrap_or(self.kind.name())
    }

    pub fn is_video(&self) -> bool {
        self.mime
            .as_deref()
            .is_some_and(|mime| mime.starts_with("video/"))
    }
}

/// What a new item is made of.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Content {
    /// Copied into the library.
    Bytes(Vec<u8>),
    /// Copied while small enough, otherwise only referred to.
    File(PathBuf),
    /// A link.
    Address,
}

/// Something to keep.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct New {
    pub kind: Kind,
    pub author: Author,
    pub at: i64,
    pub title: Option<String>,
    pub detail: Option<String>,
    pub url: Option<String>,
    pub name: Option<String>,
    pub mime: Option<String>,
    pub content: Content,
    pub source: Source,
}

/// Which items to list, newest first.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Filter {
    pub kind: Option<Kind>,
    pub author: Option<Author>,
    /// A host id.
    pub host: Option<String>,
    pub repository: Option<String>,
    /// The chat's thread or session.
    pub session: Option<String>,
    /// Words that must all appear in an item or its chat's title.
    pub query: String,
    /// The last item of the page before: its time and id.
    pub before: Option<(i64, Uuid)>,
}

/// How many items of each kind match.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    pub media: u32,
    pub mockup: u32,
    pub file: u32,
    pub link: u32,
}

impl Counts {
    pub fn of(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Media => self.media,
            Kind::Mockup => self.mockup,
            Kind::File => self.file,
            Kind::Link => self.link,
        }
    }

    pub fn total(&self) -> u32 {
        self.media + self.mockup + self.file + self.link
    }
}

/// Copies a purge removed, or would.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Purged {
    pub files: u64,
    pub bytes: u64,
}

impl std::ops::AddAssign for Purged {
    fn add_assign(&mut self, other: Self) {
        self.files += other.files;
        self.bytes += other.bytes;
    }
}

/// `text` on one line, cut to [`MAX_TITLE`] characters; `None` when blank.
pub(crate) fn line(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then(|| line.chars().take(MAX_TITLE).collect())
}

/// The type a file's name says it is, for the kinds the library tells apart.
pub fn mime_of(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        // keep-sorted start
        "apk" => "application/vnd.android.package-archive",
        "csv" => "text/csv",
        "gif" => "image/gif",
        "htm" | "html" => "text/html",
        "jpeg" | "jpg" => "image/jpeg",
        "json" => "application/json",
        "md" | "txt" => "text/plain",
        "mov" => "video/quicktime",
        "mp4" | "m4v" => "video/mp4",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "webm" => "video/webm",
        "webp" => "image/webp",
        "zip" => "application/zip",
        // keep-sorted end
        _ => "application/octet-stream",
    }
}

/// The plain extension of `name`, for a copy's file name: letters and
/// digits only, so nothing a chat names reaches a path.
pub fn extension(name: &str) -> Option<String> {
    let extension = Path::new(name).extension()?.to_str()?;
    (extension.len() <= 12 && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .then(|| extension.to_ascii_lowercase())
}

/// One page of a listing and what surrounds it, as the phones and
/// `sheprd library --json` read it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Listing {
    pub items: Vec<Item>,
    /// Whether older items match.
    pub more: bool,
    pub counts: Counts,
    /// The computers and repositories there are items from, to filter by.
    pub hosts: Vec<Host>,
    /// The answering computer as its own items name it; `None` before any
    /// was recorded there. A phone matches an item's host to a paired
    /// computer by it, as names change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<Host>,
    pub repositories: Vec<String>,
    /// What the copies on the answering computer take.
    pub stored: Purged,
}
