//! The plan limits of one provider as last read on this machine, shared by
//! every process that decides something from them: automations, and each chat
//! with a plan limit. The services rate limit these reads, so one answer
//! serves all of them for a few minutes, and only one process asks at a time.
//!
//! Only what needs no permission is read, as for [`crate::read_quietly`]. The
//! file holds percentages and times, never an account or a sign-in.

use crate::{
    Provider, Text, UsageConfig,
    model::{Kind, Report, Section, Window},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sheprd_chat_protocol::restore;
use std::{
    fs::File,
    io::{self, Read as _},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// How long an answer is reused.
pub const FRESH: Duration = Duration::from_secs(5 * 60);
/// How long a failed read is not repeated, by any process.
pub const RETRY: Duration = Duration::from_secs(60);
const MAX_FILE: u64 = 64 * 1024;
/// What chooses the account a sign-in is read from. Processes that differ in
/// one never share an answer.
const ACCOUNT_ENV: [&str; 6] = [
    "HOME",
    "CLAUDE_CONFIG_DIR",
    "ANTHROPIC_BASE_URL",
    "CODEX_HOME",
    "COPILOT_HOME",
    "XDG_DATA_HOME",
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no sign-in on this computer can be read without asking")]
    NotSignedIn,
    #[error("the last read failed; it is tried again within a minute")]
    RecentlyFailed,
    #[error(transparent)]
    Usage(#[from] crate::Error),
}

/// Every limit window a provider reported, headline ones first.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub provider: Provider,
    pub read_at: SystemTime,
    pub windows: Vec<Window>,
}

impl Reading {
    fn new(report: Report, read_at: SystemTime) -> Self {
        let further = report.sections.into_iter().filter_map(|section| {
            if let Section::Limit(window) = section {
                Some(window)
            } else {
                None
            }
        });
        Self {
            provider: report.provider,
            read_at,
            windows: report.windows.into_iter().chain(further).collect(),
        }
    }

    /// Whether this was read less than `age` ago; never for a time ahead of
    /// the clock, which was set back since.
    pub fn within(&self, age: Duration, now: SystemTime) -> bool {
        now.duration_since(self.read_at).is_ok_and(|old| old < age)
    }

    /// Whether this still says how the limits stand: read moments ago, with
    /// no window reset since.
    pub fn fresh(&self, now: SystemTime) -> bool {
        self.within(FRESH, now)
            && !self.windows.iter().any(|window| {
                window
                    .resets_at
                    .is_some_and(|at| at > self.read_at && at <= now)
            })
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Saved {
    read_ms: Option<u64>,
    failed_ms: Option<u64>,
    windows: Vec<SavedWindow>,
}

#[derive(Deserialize, Serialize)]
struct SavedWindow {
    kind: SavedKind,
    used: f64,
    resets_ms: Option<u64>,
    length_secs: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum SavedKind {
    Session,
    Daily,
    Weekly,
    Monthly,
    Named(String),
}

fn millis(at: SystemTime) -> Option<u64> {
    u64::try_from(at.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

fn time(millis: u64) -> Option<SystemTime> {
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}

impl From<&Window> for SavedWindow {
    fn from(window: &Window) -> Self {
        Self {
            kind: match &window.kind {
                Kind::Session => SavedKind::Session,
                Kind::Daily => SavedKind::Daily,
                Kind::Weekly => SavedKind::Weekly,
                Kind::Monthly => SavedKind::Monthly,
                Kind::Named(name) => SavedKind::Named(name.to_string()),
            },
            used: window.used.into(),
            resets_ms: window.resets_at.and_then(millis),
            length_secs: window.length.map(|length| length.as_secs()),
        }
    }
}

impl From<SavedWindow> for Window {
    fn from(saved: SavedWindow) -> Self {
        let kind = match saved.kind {
            SavedKind::Session => Kind::Session,
            SavedKind::Daily => Kind::Daily,
            SavedKind::Weekly => Kind::Weekly,
            SavedKind::Monthly => Kind::Monthly,
            SavedKind::Named(name) => Kind::Named(Text::service(name)),
        };
        Self::new(
            kind,
            saved.used,
            saved.resets_ms.and_then(time),
            saved.length_secs.map(Duration::from_secs),
        )
    }
}

impl Saved {
    /// A missing or unreadable file is no answer; the next read replaces it.
    fn load(path: &Path) -> Self {
        let mut bytes = Vec::new();
        let read = File::open(path)
            .and_then(|file| file.take(MAX_FILE).read_to_end(&mut bytes))
            .is_ok();
        read.then(|| serde_json::from_slice(&bytes).ok())
            .flatten()
            .unwrap_or_default()
    }

    fn save(&self, dir: &Path, path: &Path) {
        let written = serde_json::to_vec(self)
            .map_err(restore::Error::from)
            .and_then(|bytes| restore::write_private(dir, path, &bytes));
        if let Err(error) = written {
            tracing::warn!(%error, "could not keep a plan usage reading");
        }
    }

    fn reading(self, provider: Provider) -> Option<Reading> {
        Some(Reading {
            provider,
            read_at: time(self.read_ms?)?,
            windows: self.windows.into_iter().map(Window::from).collect(),
        })
    }

    fn failed_lately(&self, now: SystemTime) -> bool {
        self.failed_ms
            .and_then(time)
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|ago| ago < RETRY)
    }
}

fn dir() -> Option<PathBuf> {
    Some(sheprd_client::local_path::state_dir()?.join("usage-v1"))
}

fn name(provider: Provider) -> String {
    let mut hash = Sha256::new();
    for variable in ACCOUNT_ENV {
        let value = std::env::var_os(variable).unwrap_or_default();
        hash.update(value.as_encoded_bytes());
        hash.update([0]);
    }
    let digest = hash.finalize();
    let digest: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{digest}", provider.id())
}

/// The last answer any process kept, however old. Asks nothing.
pub fn last(provider: Provider) -> Option<Reading> {
    let path = dir()?.join(format!("{}.json", name(provider)));
    Saved::load(&path).reading(provider)
}

/// The provider's limits: the kept answer while it is fresh, else read now.
/// This waits for the service, or for another process already asking it, so
/// it never belongs on a thread that must stay responsive.
pub fn read(provider: Provider) -> Result<Reading, Error> {
    let fetch = || crate::read_quietly(provider, &UsageConfig::default());
    match dir() {
        Some(dir) if !crate::demo() => {
            read_in(&dir, &name(provider), provider, SystemTime::now, fetch)
        }
        _ => ask(fetch, SystemTime::now),
    }
}

fn ask(
    fetch: impl FnOnce() -> Option<crate::Result<Report>>,
    now: impl Fn() -> SystemTime,
) -> Result<Reading, Error> {
    let report = fetch().ok_or(Error::NotSignedIn)??;
    Ok(Reading::new(report, now()))
}

fn read_in(
    dir: &Path,
    name: &str,
    provider: Provider,
    now: impl Fn() -> SystemTime,
    fetch: impl FnOnce() -> Option<crate::Result<Report>>,
) -> Result<Reading, Error> {
    let path = dir.join(format!("{name}.json"));
    let kept = |saved: Saved| saved.reading(provider).filter(|r| r.fresh(now()));
    if let Some(reading) = kept(Saved::load(&path)) {
        return Ok(reading);
    }
    // Held while asking, so the others find the answer rather than ask too.
    // Without a lock each process asks for itself.
    let _lock = lock(dir, name)
        .inspect_err(|error| tracing::warn!(%error, "could not lock the plan usage reading"))
        .ok();
    if let Some(reading) = kept(Saved::load(&path)) {
        return Ok(reading);
    }
    let mut saved = Saved::load(&path);
    if saved.failed_lately(now()) {
        return Err(Error::RecentlyFailed);
    }
    let answer = ask(fetch, &now);
    match &answer {
        Ok(reading) => {
            saved = Saved {
                read_ms: millis(reading.read_at),
                failed_ms: None,
                windows: reading.windows.iter().map(SavedWindow::from).collect(),
            };
            saved.save(dir, &path);
        }
        Err(Error::Usage(_)) => {
            saved.failed_ms = millis(now());
            saved.save(dir, &path);
        }
        // Nothing was asked, so there is nothing to spare the service.
        Err(Error::NotSignedIn | Error::RecentlyFailed) => {}
    }
    answer
}

struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        // A child being started may briefly hold a copy of the descriptor.
        let _ = self.0.unlock();
    }
}

fn lock(dir: &Path, name: &str) -> io::Result<Lock> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(dir.join(format!("{name}.lock")))?;
    file.lock()?;
    Ok(Lock(file))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
