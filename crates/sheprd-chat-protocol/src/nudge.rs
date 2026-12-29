//! Webhooks as wake-ups (`docs/webhooks-plan.md`, "Nudges"): the automation
//! daemon tells every program that reads pull requests on a timer that
//! something changed, so it reads sooner. A nudge names what to read again
//! and nothing else; whoever gets one asks GitHub, as its timer would.
//!
//! They travel in one private file beside the chats' other shared folders,
//! holding the last [`KEPT`] and replaced whole on each write. Only the
//! daemon writes it.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};

pub mod coverage;

/// Nudges the file keeps. A reader that missed more relies on its timer.
pub const KEPT: usize = 64;
/// How often a [`Reader`] looks at the file.
pub const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The least time a reader leaves between two reads of one pull request
/// that nudges ask for.
pub const FLOOR: Duration = Duration::from_secs(10);
const MAX_BYTES: u64 = 256 * 1024;
const MAX_BRANCH: usize = 255;
const FILE: &str = "journal.json";

/// Greptile's accounts, as GraphQL and as webhooks name a GitHub App's.
pub const GREPTILE: [&str; 4] = [
    "greptile",
    "greptile[bot]",
    "greptile-apps",
    "greptile-apps[bot]",
];

/// Whether an account of GitHub's type `kind` named `login` is Greptile's:
/// a person can take the name, but not be a bot.
pub fn by_greptile(kind: Option<&str>, login: Option<&str>) -> bool {
    kind == Some("Bot") && login.is_some_and(|login| GREPTILE.contains(&login))
}

/// What kind of thing changed.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The default branch moved.
    Base,
    Checks,
    Comment,
    /// Greptile commented or reviewed.
    Greptile,
    PullRequest,
    Review,
}

/// What to read again.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Branch(String),
    /// A commit, as lowercase hex.
    Head(String),
    Pull(u64),
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct Nudge {
    /// `owner/name`, lowercase.
    repo: String,
    kind: Kind,
    target: Target,
}

impl Nudge {
    /// `None` unless every part has the form it should: the parts come from
    /// a delivery, and a branch's name is a stranger's to choose.
    pub fn new(repo: &str, kind: Kind, target: Target) -> Option<Self> {
        let nudge = Self {
            repo: repo.to_ascii_lowercase(),
            kind,
            target,
        };
        nudge.valid().then_some(nudge)
    }

    fn valid(&self) -> bool {
        let part = |part: &str| {
            !part.is_empty()
                && part.len() <= 100
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        self.repo
            .split_once('/')
            .is_some_and(|(owner, name)| part(owner) && part(name))
            && match &self.target {
                Target::Pull(number) => *number > 0,
                Target::Head(sha) => {
                    matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit())
                }
                Target::Branch(name) => {
                    !name.is_empty()
                        && name.len() <= MAX_BRANCH
                        && !name.chars().any(char::is_control)
                }
            }
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Whether it is about the pull request at `url`, whose head commit is
    /// `head` as last read.
    pub fn about_pull(&self, url: &str, head: &str) -> bool {
        crate::PullRequest::parse(url).is_some_and(|pull| {
            pull.repo.eq_ignore_ascii_case(&self.repo)
                && match &self.target {
                    Target::Pull(number) => *number == pull.number,
                    Target::Head(sha) => sha.eq_ignore_ascii_case(head),
                    Target::Branch(_) => false,
                }
        })
    }

    /// Whether a pull request was opened from `branch` of a checkout whose
    /// pull requests are in `repo` (`owner/name`), or which showed the one at
    /// `known`. With neither it could be any repository's branch: `false`.
    pub fn opened_from(&self, branch: &str, repo: Option<&str>, known: Option<&str>) -> bool {
        self.kind == Kind::PullRequest
            && matches!(&self.target, Target::Branch(name) if name == branch)
            && (repo.is_some_and(|repo| repo.eq_ignore_ascii_case(&self.repo))
                || known
                    .and_then(crate::PullRequest::parse)
                    .is_some_and(|pull| pull.repo.eq_ignore_ascii_case(&self.repo)))
    }
}

/// A nudge and its number. Numbers only grow, across daemon restarts too.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub seq: u64,
    #[serde(flatten)]
    pub nudge: Nudge,
}

#[derive(Default, Serialize, Deserialize)]
struct Journal {
    nudges: Vec<Sent>,
}

/// The folder nudges travel in, beside the worktree panels at `worktree_rail`.
pub fn dir_beside(worktree_rail: &Path) -> PathBuf {
    worktree_rail.with_file_name("nudges")
}

/// The folder nudges travel in on this computer.
pub fn directory() -> Option<PathBuf> {
    crate::inbox::directory().map(|recovery| dir_beside(&recovery))
}

fn read(path: &Path) -> io::Result<Vec<Sent>> {
    let bytes = crate::private::read_up_to(path, MAX_BYTES)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("the nudge journal is too large"));
    }
    let journal: Journal = serde_json::from_slice(&bytes)?;
    Ok(journal
        .nudges
        .into_iter()
        .filter(|sent| sent.nudge.valid())
        .collect())
}

/// Adds `nudges` to the file in `dir`, dropping the oldest past [`KEPT`].
/// `now_ms` keeps numbers growing even when the file was lost.
pub fn publish(dir: &Path, nudges: impl IntoIterator<Item = Nudge>, now_ms: u64) -> io::Result<()> {
    let path = dir.join(FILE);
    let mut kept = read(&path).unwrap_or_default();
    for nudge in nudges {
        let last = kept.last().map_or(0, |sent| sent.seq);
        kept.push(Sent {
            seq: last.saturating_add(1).max(now_ms),
            nudge,
        });
    }
    kept.drain(..kept.len().saturating_sub(KEPT));
    let bytes = serde_json::to_vec(&Journal { nudges: kept })?;
    crate::private::write(dir, &path, &bytes)
}

/// Whether the pull request at `url` is in one of `repos` (`owner/name`,
/// lowercase).
pub fn covers_pull(repos: &BTreeSet<String>, url: &str) -> bool {
    crate::PullRequest::parse(url)
        .is_some_and(|pull| repos.contains(&pull.repo.to_ascii_lowercase()))
}

/// Both files are published by rename. Two successive versions can have
/// the same size and modification time, even when their contents differ.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    inode: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        Some(Self {
            modified: meta.modified().ok()?,
            len: meta.len(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(&meta),
        })
    }

    fn unchanged(self, previous: Option<Self>) -> bool {
        // Without a file identity, reread at the usual bounded poll interval.
        cfg!(unix) && Some(self) == previous
    }
}

/// One program's place in the file. The first look only learns it: what
/// changed before a program started, it reads anyway.
#[derive(Debug, Default)]
pub struct Reader {
    path: Option<PathBuf>,
    stamp: Option<Stamp>,
    seen: Option<u64>,
    next: Option<Instant>,
    coverage: coverage::Seen,
}

impl Reader {
    /// Reads `dir`; the default one reads nothing.
    pub fn new(dir: &Path) -> Self {
        Self {
            path: Some(dir.join(FILE)),
            coverage: coverage::Seen::new(dir),
            ..Self::default()
        }
    }

    /// When [`Self::poll`] looks next, once it has looked.
    pub fn next_look(&self) -> Option<Instant> {
        self.next
    }

    /// The repositories (`owner/name`, lowercase) whose changes nudges
    /// report now, as of the last [`Self::poll`]; see [`coverage`].
    pub fn covered(&self) -> Option<&BTreeSet<String>> {
        self.coverage.at(SystemTime::now())
    }

    /// Whether nudges report what changes in `repo` (`owner/name`) now.
    pub fn covers(&self, repo: &str) -> bool {
        self.covered()
            .is_some_and(|repos| repos.contains(&repo.to_ascii_lowercase()))
    }

    /// [`Self::covers`] for the repository of the pull request at `url`.
    pub fn covers_pull(&self, url: &str) -> bool {
        self.covered().is_some_and(|repos| covers_pull(repos, url))
    }

    /// The nudges sent since the last look, oldest first, at most one look
    /// every [`LOOK_EVERY`].
    pub fn poll(&mut self, now: Instant) -> Vec<Sent> {
        let Some(path) = &self.path else {
            return Vec::new();
        };
        if self.next.is_some_and(|next| now < next) {
            return Vec::new();
        }
        self.next = Some(now + LOOK_EVERY);
        self.coverage.look();
        let Some(stamp) = Stamp::of(path) else {
            self.stamp = None;
            // Nothing was sent yet: whatever comes is new.
            self.seen.get_or_insert(0);
            return Vec::new();
        };
        if stamp.unchanged(self.stamp) {
            return Vec::new();
        }
        let Ok(sent) = read(path) else {
            return Vec::new();
        };
        self.stamp = Some(stamp);
        let last = sent.last().map_or(0, |sent| sent.seq);
        let Some(seen) = self.seen.replace(last) else {
            return Vec::new();
        };
        sent.into_iter().filter(|sent| sent.seq > seen).collect()
    }
}
