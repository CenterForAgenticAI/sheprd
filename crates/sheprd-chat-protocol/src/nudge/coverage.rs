//! Which repositories' changes webhooks report to this computer now. For
//! these a timer is only a fallback, so whoever reads their pull requests
//! asks GitHub less often and lets nudges say when.
//!
//! The automation daemon writes the list beside the nudges while deliveries
//! can reach it, and it lapses by itself: when the daemon, the relay, or the
//! webhook stops, or the computer slept, timers go back to their own pace.

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::nudge::Stamp;
use serde::{Deserialize, Serialize};

/// How long a list holds after it was written.
pub const LASTS: Duration = Duration::from_secs(180);
const MAX_BYTES: u64 = 64 * 1024;
const FILE: &str = "coverage.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Covered {
    /// `owner/name`, lowercase.
    repos: BTreeSet<String>,
    /// When it was written, in Unix milliseconds.
    at_ms: u64,
}

/// Says that from `now_ms` webhooks report what changes in `repos`
/// (`owner/name`), in place of what the file in `dir` said.
pub fn publish(dir: &Path, repos: impl IntoIterator<Item = String>, now_ms: u64) -> io::Result<()> {
    let covered = Covered {
        repos: repos
            .into_iter()
            .map(|repo| repo.to_ascii_lowercase())
            .collect(),
        at_ms: now_ms,
    };
    let bytes = serde_json::to_vec(&covered)?;
    crate::private::write(dir, &dir.join(FILE), &bytes)
}

fn read(path: &Path) -> io::Result<Covered> {
    let bytes = crate::private::read_up_to(path, MAX_BYTES)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("the webhook coverage file is too large"));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

/// The file as a [`crate::nudge::Reader`] last saw it.
#[derive(Debug, Default)]
pub(super) struct Seen {
    path: Option<PathBuf>,
    stamp: Option<Stamp>,
    covered: Covered,
}

impl Seen {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            path: Some(dir.join(FILE)),
            ..Self::default()
        }
    }

    pub(super) fn look(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        let Some(stamp) = Stamp::of(path) else {
            self.stamp = None;
            self.covered = Covered::default();
            return;
        };
        if stamp.unchanged(self.stamp) {
            return;
        }
        // One that cannot be read covers nothing.
        self.covered = read(path).unwrap_or_default();
        self.stamp = Some(stamp);
    }

    /// The repositories covered at `now`: none once the list lapsed, or
    /// when the clock was set back to before it was written.
    pub(super) fn at(&self, now: SystemTime) -> Option<&BTreeSet<String>> {
        let now = now.duration_since(UNIX_EPOCH).ok()?;
        let age = now.checked_sub(Duration::from_millis(self.covered.at_ms))?;
        (age < LASTS).then_some(&self.covered.repos)
    }
}
