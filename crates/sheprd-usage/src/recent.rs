//! The plan limits of one provider as last read on this machine, shared by
//! every process that decides something from them: automations, and each chat
//! with a plan limit. The services rate limit these reads, so one answer
//! serves all of them for a few minutes, and only one process asks at a time.
//!
//! The environment can choose whose account is read, so an answer keeps which
//! variables it came from and a salted digest of their values, and serves only
//! a process where they are the same.
//!
//! Only what needs no permission is read, as for [`crate::read_quietly`]. The
//! file holds percentages and times, never an account or a sign-in.

use crate::{
    Provider, Text, UsageConfig,
    model::{Kind, Report, Section, Window},
    probe::Consulted,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sheprd_chat_protocol::restore;
use std::{
    collections::BTreeMap,
    ffi::OsString,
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
/// The accounts whose answers are kept, the latest first.
const ACCOUNTS: usize = 8;
/// Where every sign-in is looked for.
const HOME: [&str; 2] = ["HOME", "USERPROFILE"];
/// Words in the names of variables that can point a command at an account.
const ACCOUNT_WORDS: [&str; 15] = [
    "ACCESS", "ACCOUNT", "AUTH", "CONFIG", "CRED", "DIR", "ENDPOINT", "HOME", "KEY", "PROFILE",
    "PROJECT", "REGION", "SECRET", "TOKEN", "URL",
];
/// Starts of the names each terminal or chat sets for itself.
const OWN: [&str; 4] = ["HC_", "HERDR_", "SHEPRD_", "SSH_AUTH_SOCK"];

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

/// The environment of this process, by name.
#[derive(Clone, Debug, Default)]
struct Environment(BTreeMap<OsString, OsString>);

impl Environment {
    fn current() -> Self {
        Self::of(std::env::vars_os())
    }

    fn of(variables: impl IntoIterator<Item = (OsString, OsString)>) -> Self {
        // Windows finds a variable whatever the case of its name.
        let name = |name: OsString| {
            if cfg!(windows) {
                name.to_ascii_uppercase()
            } else {
                name
            }
        };
        Self(
            variables
                .into_iter()
                .map(|(key, value)| (name(key), value))
                .collect(),
        )
    }

    /// The variables a command may choose an account by.
    fn account(&self) -> impl Iterator<Item = &str> {
        self.0.keys().filter_map(|name| {
            let name = name.to_str()?;
            let upper = name.to_ascii_uppercase();
            (ACCOUNT_WORDS.iter().any(|word| upper.contains(word))
                && !OWN.iter().any(|own| upper.starts_with(own)))
            .then_some(name)
        })
    }
}

/// The environment an answer came from, told without saying what it held.
#[derive(Clone, Default, Deserialize, Serialize)]
struct Origin {
    variables: Vec<String>,
    commands: bool,
    salt: uuid::Uuid,
    digest: String,
}

impl Origin {
    fn new(consulted: Consulted, environment: &Environment) -> Self {
        let mut variables: Vec<_> = consulted
            .variables
            .into_iter()
            .chain(HOME)
            .map(str::to_owned)
            .collect();
        variables.sort();
        variables.dedup();
        let mut origin = Self {
            variables,
            commands: consulted.commands,
            salt: uuid::Uuid::new_v4(),
            digest: String::new(),
        };
        origin.digest = origin.digest_in(environment);
        origin
    }

    /// Whether a read in `environment` would find the same account.
    fn matches(&self, environment: &Environment) -> bool {
        self.digest == self.digest_in(environment)
    }

    fn digest_in(&self, environment: &Environment) -> String {
        let mut hash = Sha256::new();
        hash.update(self.salt);
        let mut add = |name: &str| {
            let name = if cfg!(windows) {
                name.to_ascii_uppercase()
            } else {
                name.to_owned()
            };
            let value = environment.0.get(&OsString::from(&name));
            hash.update(name.as_bytes());
            hash.update([0, value.is_some().into()]);
            let value = value.map_or(&[][..], |value| value.as_encoded_bytes());
            hash.update((value.len() as u64).to_le_bytes());
            hash.update(value);
        };
        self.variables.iter().for_each(|name| add(name));
        if self.commands {
            environment.account().for_each(add);
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// The answers kept for one provider, one for each account.
#[derive(Default, Deserialize, Serialize)]
struct Accounts {
    accounts: Vec<Saved>,
}

#[derive(Default, Deserialize, Serialize)]
struct Saved {
    origin: Origin,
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

impl Accounts {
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

    /// What was kept for the account `environment` chooses.
    fn take(&mut self, environment: &Environment) -> Option<Saved> {
        let found = self
            .accounts
            .iter()
            .position(|saved| saved.origin.matches(environment))?;
        Some(self.accounts.remove(found))
    }

    fn save(mut self, saved: Saved, dir: &Path, path: &Path) {
        self.accounts.insert(0, saved);
        self.accounts.truncate(ACCOUNTS);
        let written = serde_json::to_vec(&self)
            .map_err(restore::Error::from)
            .and_then(|bytes| restore::write_private(dir, path, &bytes));
        if let Err(error) = written {
            tracing::warn!(%error, "could not keep a plan usage reading");
        }
    }
}

impl Saved {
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

/// The last answer any process kept for this one's account, however old.
/// Asks nothing.
pub fn last(provider: Provider) -> Option<Reading> {
    let path = dir()?.join(format!("{}.json", provider.id()));
    Accounts::load(&path)
        .take(&Environment::current())?
        .reading(provider)
}

type Answer = (Option<crate::Result<Report>>, Consulted);

/// The provider's limits: the kept answer while it is fresh, else read now.
/// This waits for the service, or for another process already asking it, so
/// it never belongs on a thread that must stay responsive.
pub fn read(provider: Provider) -> Result<Reading, Error> {
    let fetch = || crate::read_consulting(provider, &UsageConfig::default());
    match dir() {
        Some(dir) if !crate::demo() => read_in(
            &dir,
            provider,
            &Environment::current(),
            SystemTime::now,
            fetch,
        ),
        _ => reading(fetch().0, SystemTime::now()),
    }
}

fn reading(answer: Option<crate::Result<Report>>, now: SystemTime) -> Result<Reading, Error> {
    let report = answer.ok_or(Error::NotSignedIn)??;
    Ok(Reading::new(report, now))
}

fn read_in(
    dir: &Path,
    provider: Provider,
    environment: &Environment,
    now: impl Fn() -> SystemTime,
    fetch: impl FnOnce() -> Answer,
) -> Result<Reading, Error> {
    let path = dir.join(format!("{}.json", provider.id()));
    let fresh = |saved: Saved| saved.reading(provider).filter(|r| r.fresh(now()));
    if let Some(reading) = Accounts::load(&path).take(environment).and_then(fresh) {
        return Ok(reading);
    }
    // Held while asking, so the others find the answer rather than ask too.
    // Without a lock each process asks for itself.
    let _lock = lock(dir, provider.id())
        .inspect_err(|error| tracing::warn!(%error, "could not lock the plan usage reading"))
        .ok();
    let mut accounts = Accounts::load(&path);
    let kept = accounts.take(environment).unwrap_or_default();
    if kept.failed_lately(now()) {
        return Err(Error::RecentlyFailed);
    }
    // Kept while this waited for the lock.
    let kept = match kept.reading(provider) {
        Some(reading) if reading.fresh(now()) => return Ok(reading),
        kept => kept,
    };
    let (answer, consulted) = fetch();
    let answer = reading(answer, now());
    let failed_ms = match &answer {
        Ok(_) => None,
        Err(Error::Usage(_)) => millis(now()),
        // Nothing was asked, so there is nothing to spare the service.
        Err(Error::NotSignedIn | Error::RecentlyFailed) => return answer,
    };
    // A failure keeps the last answer beside it.
    let last = answer.as_ref().ok().or(kept.as_ref());
    let saved = Saved {
        origin: Origin::new(consulted, environment),
        read_ms: last.and_then(|reading| millis(reading.read_at)),
        failed_ms,
        windows: last
            .map(|reading| reading.windows.iter().map(SavedWindow::from).collect())
            .unwrap_or_default(),
    };
    accounts.save(saved, dir, &path);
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
