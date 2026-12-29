//! How much of each account's hourly allowance is left, as the last calls of
//! every program on this computer reported it.

use crate::github_calls::{Call, FILE, GRAPHQL, Left};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The most of the log read when a program starts, or at one look.
const MAX_READ: u64 = 512 * 1024;
/// Two reports within this of one another are of the same counter.
const SAME_RESET_MS: u64 = 90 * 1_000;
/// How long a refusal holds when GitHub did not say until when.
const REFUSED_MS: u64 = 5 * 60 * 1_000;
const HOUR_MS: u64 = 60 * 60 * 1_000;
/// The most a timer is slowed.
const MAX_STRETCH: f32 = 8.0;

/// How fast to ask GitHub on a timer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// How many times longer than usual to wait between reads.
    pub stretch: f32,
    /// GitHub refuses the account for this much longer: ask nothing.
    pub refused: Option<Duration>,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            stretch: 1.0,
            refused: None,
        }
    }
}

impl Pace {
    /// `wait` at this pace, at least until a refusal ends.
    pub fn apply(&self, wait: Duration) -> Duration {
        wait.mul_f32(self.stretch)
            .max(self.refused.unwrap_or_default())
    }
}

/// One allowance of an account. GitHub was seen to keep two at once for one
/// account, with resets of their own, and refuses while either is spent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counter {
    pub left: Left,
    /// When GitHub reported it, in Unix milliseconds.
    pub at_ms: u64,
}

#[derive(Clone, Debug, Default)]
struct Account {
    counters: Vec<Counter>,
    refused_until_ms: u64,
}

/// What each account has left, as far as the log was read.
#[derive(Clone, Debug, Default)]
pub struct Budget {
    accounts: BTreeMap<String, Account>,
    /// Last reported viewer per gh sign-in, shared only by matching callers.
    gh: BTreeMap<String, String>,
    /// This process's sign-in, refreshed off the UI thread.
    identity: Option<String>,
}

/// The log, followed as it grows.
#[derive(Debug)]
pub(super) struct Log {
    path: PathBuf,
    cursor: Cursor,
    next: Option<Instant>,
    pub(super) budget: Budget,
}

impl Log {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE),
            cursor: Cursor::default(),
            next: None,
            budget: Budget::default(),
        }
    }

    /// Takes in what was logged since the last look, at most one look every
    /// [`LOOK_EVERY`]. Whether anything was.
    pub(super) fn poll(&mut self, now: Instant, identity: impl FnOnce() -> Option<String>) -> bool {
        if self.next.is_some_and(|next| now < next) {
            return false;
        }
        self.next = Some(now + LOOK_EVERY);
        // Only callers using gh need to read its sign-in file.
        let switched = identity().is_some_and(|id| {
            let changed = self.budget.identity.as_ref() != Some(&id);
            self.budget.identity = Some(id);
            changed
        });
        // One that cannot be read says nothing new.
        self.read().unwrap_or(false) || switched
    }

    fn read(&mut self) -> std::io::Result<bool> {
        // A rename can happen at any time. Identify and read the same handle.
        let mut file = fs::File::open(&self.path)?;
        let meta = file.metadata()?;
        let start = self.cursor.start(&meta);
        if start == meta.len() {
            if start == 0 {
                self.cursor = Cursor::default();
            }
            return Ok(false);
        }
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.take(MAX_READ).read_to_end(&mut bytes)?;
        // A line another program is still writing is read next time.
        let whole = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);
        bytes.truncate(whole);
        let new = self.cursor.advance(&meta, start, &bytes);
        for line in new.split(|byte| *byte == b'\n') {
            // The first may be cut, and a later version's may not parse.
            if let Ok(call) = serde_json::from_slice::<Call>(line) {
                self.budget.take(&call);
            }
        }
        Ok(!new.is_empty())
    }
}

/// An offset is meaningful only in the file that supplied it. A replacement
/// may already be as long as the old log when the next poll runs.
#[cfg(unix)]
#[derive(Debug, Default)]
struct Cursor {
    device: u64,
    inode: u64,
    offset: u64,
}

#[cfg(unix)]
impl Cursor {
    fn start(&self, meta: &fs::Metadata) -> u64 {
        use std::os::unix::fs::MetadataExt;
        let oldest = meta.len().saturating_sub(MAX_READ);
        if self.device == meta.dev() && self.inode == meta.ino() && self.offset <= meta.len() {
            self.offset.max(oldest)
        } else {
            oldest
        }
    }

    fn advance<'a>(&mut self, meta: &fs::Metadata, start: u64, bytes: &'a [u8]) -> &'a [u8] {
        use std::os::unix::fs::MetadataExt;
        self.device = meta.dev();
        self.inode = meta.ino();
        self.offset = start + bytes.len() as u64;
        bytes
    }
}

/// Without a stable file ID, compare the overlapping part of the bounded
/// tail. Windows can preserve creation times across a rename and recreate.
#[cfg(not(unix))]
#[derive(Debug, Default)]
struct Cursor {
    start: u64,
    previous: Vec<u8>,
}

#[cfg(not(unix))]
impl Cursor {
    fn start(&self, meta: &fs::Metadata) -> u64 {
        meta.len().saturating_sub(MAX_READ)
    }

    fn advance<'a>(&mut self, _: &fs::Metadata, start: u64, bytes: &'a [u8]) -> &'a [u8] {
        let overlap = start
            .checked_sub(self.start)
            .and_then(|offset| usize::try_from(offset).ok())
            .and_then(|offset| self.previous.get(offset..))
            .unwrap_or_default();
        let new = bytes.strip_prefix(overlap).unwrap_or(bytes);
        if start != self.start || !new.is_empty() || bytes.len() != self.previous.len() {
            self.start = start;
            self.previous.clear();
            self.previous.extend_from_slice(bytes);
        }
        new
    }
}

impl Budget {
    fn take(&mut self, call: &Call) {
        if call.resource != GRAPHQL {
            return;
        }
        let identity = call.gh_identity.as_ref().filter(|_| call.gh);
        if let (Some(id), Some(login)) = (identity, &call.account) {
            self.gh.insert(id.clone(), login.clone());
        }
        // Old log lines without an identity still count for a named login.
        let known = identity.and_then(|id| self.gh.get(id));
        let Some(login) = call.account.as_ref().or(known).cloned() else {
            return;
        };
        let account = self.accounts.entry(login).or_default();
        if let Some(left) = call.left {
            account
                .counters
                .retain(|known| known.left.reset_ms.abs_diff(left.reset_ms) > SAME_RESET_MS);
            account
                .counters
                .retain(|known| known.left.reset_ms > call.at_ms);
            account.counters.push(Counter {
                left,
                at_ms: call.at_ms,
            });
        }
        let spent = call.left.filter(|left| left.remaining == 0);
        let until = match spent {
            Some(left) => left.reset_ms,
            None if call.refused => call.at_ms.saturating_add(REFUSED_MS),
            None => return,
        };
        // Never past an hour, whatever a clock or a line says.
        let until = until.min(call.at_ms.saturating_add(HOUR_MS));
        account.refused_until_ms = account.refused_until_ms.max(until);
    }

    /// The allowance of `account` that runs out first.
    pub fn tightest(&self, account: &str, now_ms: u64) -> Option<Counter> {
        self.accounts
            .get(&account.to_ascii_lowercase())?
            .counters
            .iter()
            .filter(|counter| counter.left.reset_ms > now_ms)
            .min_by_key(|counter| counter.left.remaining)
            .copied()
    }

    /// How fast `account`, or whom `gh` asks as, should ask at `now_ms`:
    /// slower once what is left would not last until it refills.
    pub fn pace(&self, account: Option<&str>, now_ms: u64) -> Pace {
        let Some(login) = account
            .map(str::to_ascii_lowercase)
            .or_else(|| self.gh.get(self.identity.as_ref()?).cloned())
        else {
            return Pace::default();
        };
        let refused = self
            .accounts
            .get(&login)
            .and_then(|account| account.refused_until_ms.checked_sub(now_ms))
            .filter(|wait| *wait > 0)
            .map(Duration::from_millis);
        let stretch = self
            .accounts
            .get(&login)
            .into_iter()
            .flat_map(|account| &account.counters)
            .map(|counter| stretch(&counter.left, now_ms))
            .fold(1.0, f32::max);
        Pace { stretch, refused }
    }
}

/// How much slower than usual to go so that `left` lasts: the share of the
/// hour still ahead over the share of the allowance left. Not while over
/// half is left, as busy minutes even out.
fn stretch(left: &Left, now_ms: u64) -> f32 {
    let Some(ahead) = left.reset_ms.checked_sub(now_ms).filter(|ahead| *ahead > 0) else {
        return 1.0;
    };
    if left.limit == 0 || left.remaining.saturating_mul(2) > left.limit {
        return 1.0;
    }
    let ahead = ahead.min(HOUR_MS) as f32 / HOUR_MS as f32;
    let kept = left.remaining.max(1) as f32 / left.limit as f32;
    (ahead / kept).clamp(1.0, MAX_STRETCH)
}
