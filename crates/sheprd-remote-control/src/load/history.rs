//! This computer's busy peaks over the last 90 days, which a phone charts to
//! tell when the machine runs short. The load thread records every sample
//! into a half hour bucket; a closed bucket keeps the 95th percentile of its
//! CPU and memory shares, so a short spike does not read as a busy half
//! hour. Closed buckets are saved to `load-history.json` in the state
//! directory; the open one is lost on restart.
//!
//! `GET /api/v2/load/history?range=7d` answers at most [`MOST`] steps, each
//! the busiest bucket in it, sized from [`LADDER`] to fit the range. Steps
//! start at whole multiples of their size since the Unix epoch, so a day
//! runs from midnight UTC, whatever the phone's time zone.

use serde::{Deserialize, Serialize};
use sheprd_client::link::ops::{Metrics, MetricsRange};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

/// Minutes in a bucket.
pub(crate) const BUCKET: u32 = 30;
/// Buckets kept: 90 days.
const KEPT: usize = 90 * 24 * 60 / BUCKET as usize;
/// Most steps one answer holds.
pub(crate) const MOST: u32 = 48;
/// Step sizes in minutes, smallest first, each whole buckets; a range takes
/// the first that gives at most [`MOST`] steps.
const LADDER: [u32; 9] = [30, 60, 120, 240, 360, 720, 1440, 2880, 4320];
const FILE: &str = "load-history.json";
const VERSION: u32 = 1;

/// How far back an answer reaches.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub(crate) enum Range {
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
}

impl Range {
    fn minutes(self) -> u32 {
        const DAY: u32 = 24 * 60;
        match self {
            Self::Day => DAY,
            Self::Week => 7 * DAY,
            Self::Month => 30 * DAY,
            Self::Quarter => 90 * DAY,
        }
    }

    /// The step in minutes: the smallest that fits the range in [`MOST`].
    pub(crate) fn step(self) -> u32 {
        let minutes = self.minutes();
        LADDER
            .into_iter()
            .find(|step| minutes.div_ceil(*step) <= MOST)
            .unwrap_or(LADDER[LADDER.len() - 1])
    }
}

/// How many samples read each whole percentage, for a percentile without
/// keeping the samples. A bucket takes 360 at most.
#[derive(Clone, Debug)]
struct Spread([u16; 101]);

impl Default for Spread {
    fn default() -> Self {
        Self([0; 101])
    }
}

impl Spread {
    fn add(&mut self, percent: u8) {
        let slot = &mut self.0[usize::from(percent.min(100))];
        *slot = slot.saturating_add(1);
    }

    /// The share 95% of the samples stay at or under; None without any.
    fn busy(&self) -> Option<u8> {
        let total: u32 = self.0.iter().map(|count| u32::from(*count)).sum();
        // The rank of the 95th percentile, counted from one.
        let rank = (total * 95).div_ceil(100).max(1);
        let mut seen = 0;
        (0..=100u8).find(|percent| {
            seen += u32::from(self.0[usize::from(*percent)]);
            total > 0 && seen >= rank
        })
    }
}

/// A closed bucket: its index (minutes since the epoch over [`BUCKET`]),
/// then its busy CPU and memory shares.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Bucket(u32, u8, u8);

#[derive(Debug, Default)]
struct Open {
    index: u32,
    cpu: Spread,
    memory: Spread,
}

impl Open {
    fn close(&self) -> Option<Bucket> {
        Some(Bucket(self.index, self.cpu.busy()?, self.memory.busy()?))
    }
}

#[derive(Debug, Default)]
pub(crate) struct History {
    /// Closed buckets, oldest first, at most [`KEPT`].
    buckets: VecDeque<Bucket>,
    open: Option<Open>,
}

/// What an answer holds: per step, oldest first, the busiest share in it,
/// or None where the computer was off or the daemon not running.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct View {
    pub(crate) step_minutes: u32,
    /// When the last step ends, in milliseconds since the epoch.
    pub(crate) end_ms: u64,
    pub(crate) cpu: Vec<Option<u8>>,
    pub(crate) memory: Vec<Option<u8>>,
}

impl History {
    /// Adds a sample taken at `minute` (since the epoch). Answers true when
    /// it closed a bucket, which is then worth saving.
    pub(crate) fn record(&mut self, minute: u32, cpu: u8, memory: u8) -> bool {
        let index = minute / BUCKET;
        let mut closed = false;
        if self.open.as_ref().is_some_and(|open| open.index != index) {
            closed = self.close();
        }
        let open = self.open.get_or_insert_with(|| Open {
            index,
            cpu: Spread::default(),
            memory: Spread::default(),
        });
        open.cpu.add(cpu);
        open.memory.add(memory);
        closed
    }

    fn close(&mut self) -> bool {
        let Some(bucket) = self.open.take().and_then(|open| open.close()) else {
            return false;
        };
        match self.buckets.back() {
            // A clock set back lands in a bucket already closed: it is
            // dropped rather than reordering the history.
            Some(last) if last.0 >= bucket.0 => return false,
            _ => self.buckets.push_back(bucket),
        }
        let oldest = bucket.0.saturating_sub(KEPT as u32 - 1);
        while self.buckets.front().is_some_and(|first| first.0 < oldest) {
            self.buckets.pop_front();
        }
        true
    }

    /// The steps of `range` up to the one holding `minute`, the open bucket
    /// included.
    pub(crate) fn view(&self, range: Range, minute: u32) -> View {
        self.view_with(range, minute, Vec::new())
    }

    /// Also with `others`, buckets this history does not hold.
    fn view_with(&self, range: Range, minute: u32, others: Vec<Bucket>) -> View {
        let step = range.step();
        let count = range.minutes().div_ceil(step);
        let last = minute / step;
        let first = last.saturating_sub(count - 1);
        let mut cpu = vec![None; count as usize];
        let mut memory = vec![None; count as usize];
        let open = self.open.as_ref().and_then(Open::close);
        let kept = self.buckets.iter().copied().chain(open);
        for Bucket(index, busy_cpu, busy_memory) in kept.chain(others) {
            let at = index * BUCKET / step;
            if !(first..=last).contains(&at) {
                continue;
            }
            let slot = (at - first) as usize;
            cpu[slot] = cpu[slot].max(Some(busy_cpu));
            memory[slot] = memory[slot].max(Some(busy_memory));
        }
        View {
            step_minutes: step,
            end_ms: (u64::from(last) + 1) * u64::from(step) * 60_000,
            cpu,
            memory,
        }
    }

    /// Buckets for the half hours of `minutes` this history lacks: the one
    /// still open, which is not saved, and one a restart lost.
    fn missing(&self, minutes: impl Iterator<Item = (u32, u8, u8)>) -> Vec<Bucket> {
        let open = self.open.as_ref().map(|open| open.index);
        let mut missing: BTreeMap<u32, Open> = BTreeMap::new();
        for (minute, cpu, memory) in minutes {
            let index = minute / BUCKET;
            let kept = self.buckets.binary_search_by_key(&index, |bucket| bucket.0);
            if kept.is_ok() || open == Some(index) {
                continue;
            }
            let bucket = missing.entry(index).or_default();
            bucket.index = index;
            bucket.cpu.add(cpu);
            bucket.memory.add(memory);
        }
        missing.values().filter_map(Open::close).collect()
    }
}

/// The saved form.
#[derive(Deserialize, Serialize)]
struct Saved {
    version: u32,
    bucket_minutes: u32,
    buckets: Vec<Bucket>,
}

/// The history the load thread writes and the API reads, with its file.
#[derive(Debug)]
pub(crate) struct Store {
    path: Option<PathBuf>,
    history: Mutex<History>,
}

impl Store {
    /// Reads the saved history; a missing, unreadable, or older file starts
    /// an empty one.
    pub(crate) fn open(state_dir: &Path) -> Self {
        let path = state_dir.join(FILE);
        let buckets = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Saved>(&bytes) {
                Ok(saved) if saved.version == VERSION && saved.bucket_minutes == BUCKET => {
                    let mut buckets = saved.buckets;
                    buckets.sort_by_key(|bucket| bucket.0);
                    buckets.dedup_by_key(|bucket| bucket.0);
                    let skip = buckets.len().saturating_sub(KEPT);
                    buckets.into_iter().skip(skip).collect()
                }
                Ok(_) => VecDeque::new(),
                Err(error) => {
                    tracing::warn!(%error, "Could not read this computer's load history; starting a new one");
                    VecDeque::new()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => VecDeque::new(),
            Err(error) => {
                tracing::warn!(%error, "Could not read this computer's load history; starting a new one");
                VecDeque::new()
            }
        };
        Self {
            path: Some(path),
            history: Mutex::new(History {
                buckets,
                open: None,
            }),
        }
    }

    /// A history kept in memory only, for tests.
    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        Self {
            path: None,
            history: Mutex::new(History::default()),
        }
    }

    fn history(&self) -> std::sync::MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records a sample taken `now`, saving once a bucket closes. Runs on
    /// the load thread, so the write never holds up a request.
    pub(crate) fn record(&self, now: SystemTime, cpu: u8, memory: u8) {
        let saved = {
            let mut history = self.history();
            if !history.record(minute(now), cpu, memory) {
                return;
            }
            Saved {
                version: VERSION,
                bucket_minutes: BUCKET,
                buckets: history.buckets.iter().copied().collect(),
            }
        };
        if let Some(path) = &self.path
            && let Err(error) = save(path, &saved)
        {
            tracing::warn!(%error, "Could not save this computer's load history");
        }
    }

    pub(crate) fn view(&self, range: Range, now: SystemTime) -> View {
        self.history().view(range, minute(now))
    }
}

impl Store {
    /// Puts the busy peaks kept here into `metrics`, over its own minutes'
    /// peaks: those go back a day only, and a chart must not read a brief
    /// spike one way today and another tomorrow. `minutes`, each with its CPU
    /// and memory, stand in for a half hour not kept, such as the one still
    /// open. Ranges under a day are finer than a bucket.
    pub(crate) fn fill(
        &self,
        range: MetricsRange,
        now: SystemTime,
        minutes: impl Iterator<Item = (u32, u8, u8)>,
        metrics: &mut Metrics,
    ) {
        let range = match range {
            MetricsRange::Hour | MetricsRange::SixHours => return,
            MetricsRange::Day => Range::Day,
            MetricsRange::Week => Range::Week,
            MetricsRange::Month => Range::Month,
            MetricsRange::Quarter => Range::Quarter,
        };
        let history = self.history();
        let view = history.view_with(range, minute(now), history.missing(minutes));
        for (own, kept) in [
            (&mut metrics.cpu, view.cpu),
            (&mut metrics.memory, view.memory),
        ] {
            for (own, kept) in own.iter_mut().zip(kept) {
                *own = kept;
            }
        }
    }
}

pub(super) fn minute(now: SystemTime) -> u32 {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    u32::try_from(seconds / 60).unwrap_or(u32::MAX)
}

pub(super) fn save(path: &Path, saved: &impl Serialize) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(saved).map_err(std::io::Error::other)?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut file, &bytes)?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
