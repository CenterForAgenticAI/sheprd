//! What this computer's agents and load did, minute by minute for a day and
//! by the half hour for 90, for Sheprd's Usage > Machines on any computer
//! (`metrics.history` in `ops`). Only counts are kept: no name, folder, or
//! command.
//!
//! Each closed minute is one line appended to `metrics-minutes.jsonl`, so a
//! minute costs a few dozen bytes. A finished half hour goes to
//! `metrics-history.json`. The open minute is lost on restart.

use super::history::{minute, save};
use serde::{Deserialize, Serialize};
use sheprd_client::link::ops::{Metrics, MetricsRange};
use std::{
    collections::VecDeque,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    thread,
    time::{Duration, SystemTime},
};

const MINUTES_FILE: &str = "metrics-minutes.jsonl";
const HALVES_FILE: &str = "metrics-history.json";
/// In the default state directory: the directory of a service that was
/// given another, so that [`recorded_in`] finds its history.
const ELSEWHERE_FILE: &str = "metrics-directory";
/// How much later another directory's last minute must be to be read
/// instead: two services at once must not take turns.
const NEWER_MINUTES: u32 = 5;
const VERSION: u32 = 1;
const HALF: u32 = 30;
/// Minutes kept: a day, and the half hour a day's first step may start in.
const KEPT_MINUTES: usize = 24 * 60 + HALF as usize;
/// Half hours kept: 90 days, and the two days a first step may start in.
const KEPT_HALVES: usize = 92 * 48;
/// The minutes file is rewritten once it holds this many lines.
const MOST_LINES: usize = 2 * KEPT_MINUTES;
/// Far over [`MOST_LINES`] of the longest line, and 90 days of half hours.
const MAX_FILE: u64 = 1024 * 1024;
/// The most minutes ahead of a new one that are taken for a wrong clock's.
const MOST_AHEAD: usize = 4 * 60;
const INTERVAL: Duration = Duration::from_secs(5);
/// Agents are taken to have kept their state between two samples no further
/// apart than this; a longer gap is a sleeping computer.
const LONGEST: Duration = Duration::from_secs(20);

/// One reading.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sample {
    /// CPU and memory in percent, once read.
    pub(crate) load: Option<(u8, u8)>,
    pub(crate) working: u16,
    pub(crate) waiting: u16,
}

/// The agents of a span: the most at once, and the time they spent.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
struct Agents {
    #[serde(rename = "w")]
    working: u16,
    #[serde(rename = "b")]
    waiting: u16,
    #[serde(rename = "ws")]
    working_seconds: u32,
    #[serde(rename = "bs")]
    waiting_seconds: u32,
}

impl Agents {
    fn add(&mut self, other: Self) {
        self.working = self.working.max(other.working);
        self.waiting = self.waiting.max(other.waiting);
        self.working_seconds = self.working_seconds.saturating_add(other.working_seconds);
        self.waiting_seconds = self.waiting_seconds.saturating_add(other.waiting_seconds);
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Minute {
    #[serde(rename = "m")]
    at: u32,
    /// The busiest samples.
    #[serde(rename = "c", default, skip_serializing_if = "Option::is_none")]
    cpu: Option<u8>,
    #[serde(rename = "r", default, skip_serializing_if = "Option::is_none")]
    memory: Option<u8>,
    #[serde(flatten)]
    agents: Agents,
}

/// A half hour, by its index since the epoch.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Half {
    #[serde(rename = "h")]
    at: u32,
    #[serde(flatten)]
    agents: Agents,
}

#[derive(Default, Deserialize, Serialize)]
struct Saved {
    version: u32,
    machine: String,
    halves: Vec<Half>,
}

/// What the files hold.
#[derive(Debug, Default)]
pub(crate) struct History {
    machine: String,
    minutes: VecDeque<Minute>,
    /// Finished half hours; later ones are still only in `minutes`.
    halves: VecDeque<Half>,
}

fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    match std::fs::File::open(path) {
        Ok(file) => file.take(MAX_FILE).read_to_end(&mut bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    Ok(bytes)
}

impl History {
    /// Reads the files in `dir`. What is missing or damaged is left out: a
    /// line cut short by a crash loses that minute alone.
    pub(crate) fn read(dir: &Path) -> Self {
        let bytes = |name: &str| {
            read(&dir.join(name)).unwrap_or_else(|error| {
                tracing::warn!(%error, name, "Could not read this computer's metrics history");
                Vec::new()
            })
        };
        let saved = serde_json::from_slice::<Saved>(&bytes(HALVES_FILE))
            .ok()
            .filter(|saved| saved.version == VERSION)
            .unwrap_or_default();
        let mut history = Self {
            machine: saved.machine,
            ..Self::default()
        };
        for half in saved.halves {
            if history.halves.back().is_none_or(|last| last.at < half.at) {
                history.halves.push_back(half);
            }
        }
        for line in bytes(MINUTES_FILE).split(|byte| *byte == b'\n') {
            if let Ok(minute) = serde_json::from_slice::<Minute>(line) {
                history.push(minute);
            }
        }
        history
    }

    /// Adds a closed minute. One not after the last, from a clock set back,
    /// is dropped: false.
    fn push(&mut self, minute: Minute) -> bool {
        if self.minutes.back().is_some_and(|last| last.at >= minute.at) {
            return false;
        }
        self.minutes.push_back(minute);
        while self.minutes.len() > KEPT_MINUTES {
            self.minutes.pop_front();
        }
        true
    }

    /// Drops what a clock that was briefly ahead recorded after `now`, which
    /// would keep out every minute until then. A clock that is itself behind,
    /// as one before its first sync, finds most of the history ahead, or all
    /// of it, and leaves it. True when it dropped any.
    fn drop_ahead(&mut self, now: u32) -> bool {
        let ahead = self.minutes.iter().rev();
        let ahead = ahead.take_while(|minute| minute.at > now).count();
        // One set back a little only waits.
        let little = self
            .minutes
            .back()
            .is_none_or(|last| last.at <= now.saturating_add(NEWER_MINUTES));
        if little || ahead > MOST_AHEAD || ahead == self.minutes.len() {
            return false;
        }
        self.minutes.truncate(self.minutes.len() - ahead);
        // The half hour of `now` was filed too early, when the clock jumped:
        // its minutes are all kept, and file it again once it ends.
        while self.halves.back().is_some_and(|half| half.at >= now / HALF) {
            self.halves.pop_back();
        }
        true
    }

    /// The half hours no longer than a day old that are only in `minutes`.
    fn unfiled(&self) -> Vec<Half> {
        let filed = self.halves.back().map(|half| half.at);
        let mut halves: Vec<Half> = Vec::new();
        for minute in &self.minutes {
            let at = minute.at / HALF;
            if filed.is_some_and(|filed| at <= filed) {
                continue;
            }
            match halves.last_mut() {
                Some(half) if half.at == at => half.agents.add(minute.agents),
                _ => halves.push(Half {
                    at,
                    agents: minute.agents,
                }),
            }
        }
        halves
    }

    /// Files the half hours finished before `current`. True when there was
    /// one.
    fn file(&mut self, current: u32) -> bool {
        let finished: Vec<Half> = self
            .unfiled()
            .into_iter()
            .filter(|half| half.at < current)
            .collect();
        let any = !finished.is_empty();
        self.halves.extend(finished);
        while self.halves.len() > KEPT_HALVES {
            self.halves.pop_front();
        }
        any
    }

    /// The minutes whose load was read, each with its CPU and memory.
    pub(crate) fn loads(&self) -> impl Iterator<Item = (u32, u8, u8)> {
        let minutes = self.minutes.iter();
        minutes.filter_map(|minute| Some((minute.at, minute.cpu?, minute.memory?)))
    }

    /// The steps of `range` up to the one holding `now`.
    pub(crate) fn view(&self, range: MetricsRange, now: SystemTime) -> Metrics {
        let (step, steps) = (range.step(), range.steps());
        let last = minute(now) / step;
        let first = last.saturating_sub(u32::try_from(steps).unwrap_or(u32::MAX) - 1);
        let slot = |at: u32| {
            let at = at / step;
            (first..=last).contains(&at).then(|| (at - first) as usize)
        };
        let mut metrics = Metrics {
            machine: self.machine.clone(),
            last_step: last,
            cpu: vec![None; steps],
            memory: vec![None; steps],
            working: vec![None; steps],
            waiting: vec![None; steps],
            working_seconds: vec![None; steps],
            waiting_seconds: vec![None; steps],
        };
        let mut add = |slot: usize, agents: Agents| {
            let (working, waiting) = (&mut metrics.working[slot], &mut metrics.waiting[slot]);
            *working = (*working).max(Some(agents.working));
            *waiting = (*waiting).max(Some(agents.waiting));
            for (total, seconds) in [
                (&mut metrics.working_seconds[slot], agents.working_seconds),
                (&mut metrics.waiting_seconds[slot], agents.waiting_seconds),
            ] {
                *total = Some(total.unwrap_or(0).saturating_add(seconds));
            }
        };
        if step < HALF {
            for minute in &self.minutes {
                if let Some(slot) = slot(minute.at) {
                    add(slot, minute.agents);
                }
            }
        } else {
            for half in self.halves.iter().copied().chain(self.unfiled()) {
                if let Some(slot) = slot(half.at * HALF) {
                    add(slot, half.agents);
                }
            }
        }
        for minute in &self.minutes {
            if let Some(slot) = slot(minute.at) {
                metrics.cpu[slot] = metrics.cpu[slot].max(minute.cpu);
                metrics.memory[slot] = metrics.memory[slot].max(minute.memory);
            }
        }
        metrics
    }
}

/// Where this computer's service records: `default`, or the directory it
/// was last given when that has the later history.
pub(crate) fn recorded_in(default: &Path) -> PathBuf {
    let elsewhere = std::fs::read_to_string(default.join(ELSEWHERE_FILE))
        .map(PathBuf::from)
        .ok()
        .filter(|dir| dir.is_absolute());
    let last = |dir: &Path| History::read(dir).minutes.back().map(|minute| minute.at);
    match elsewhere {
        Some(dir) if last(&dir) > last(default).map(|at| at.saturating_add(NEWER_MINUTES)) => dir,
        _ => default.to_owned(),
    }
}

/// Says in `default` that the service records in `dir`, when they differ.
fn announce(dir: &Path, default: &Path) -> std::io::Result<()> {
    let dir = std::path::absolute(dir)?;
    if dir == default {
        return Ok(());
    }
    // A path that is not Unicode stays unannounced.
    let Some(text) = dir.to_str() else {
        return Ok(());
    };
    if let Some(parent) = default.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::desktop::files::create_private_dir(default).map_err(std::io::Error::other)?;
    let mut file = tempfile::NamedTempFile::new_in(default)?;
    file.write_all(text.as_bytes())?;
    file.persist(default.join(ELSEWHERE_FILE))
        .map_err(|error| error.error)?;
    Ok(())
}

/// Records into the files of one state directory, which one daemon owns.
struct Recorder {
    dir: PathBuf,
    history: History,
    open: Option<Minute>,
    sampled: Option<SystemTime>,
    /// Time between samples not yet a whole second, for the next one.
    carried: Duration,
    lines: usize,
}

impl Recorder {
    fn open(dir: &Path) -> Self {
        let mut history = History::read(dir);
        if history.machine.is_empty() {
            history.machine = machine();
        }
        let recorder = Self {
            dir: dir.to_owned(),
            history,
            open: None,
            sampled: None,
            carried: Duration::ZERO,
            // Starts the file over, dropping what `read` left out.
            lines: MOST_LINES,
        };
        recorder.save();
        recorder
    }

    fn record(&mut self, now: SystemTime, sample: Sample) {
        let since = self
            .sampled
            .replace(now)
            .and_then(|last| now.duration_since(last).ok())
            .filter(|since| *since <= LONGEST);
        // Samples are a little over five seconds apart; rounding each would
        // add up over a day.
        let elapsed = since.map_or(Duration::ZERO, |since| since + self.carried);
        self.carried = Duration::from_nanos(elapsed.subsec_nanos().into());
        let since = u32::try_from(elapsed.as_secs()).unwrap_or(0);
        let at = minute(now);
        if self.open.is_some_and(|open| open.at != at)
            && let Some(closed) = self.open.take()
        {
            self.close(closed, at);
        }
        let open = self.open.get_or_insert(Minute {
            at,
            cpu: None,
            memory: None,
            agents: Agents::default(),
        });
        if let Some((cpu, memory)) = sample.load {
            open.cpu = open.cpu.max(Some(cpu));
            open.memory = open.memory.max(Some(memory));
        }
        open.agents.add(Agents {
            working: sample.working,
            waiting: sample.waiting,
            working_seconds: since.saturating_mul(sample.working.into()),
            waiting_seconds: since.saturating_mul(sample.waiting.into()),
        });
    }

    fn close(&mut self, closed: Minute, now: u32) {
        if self.history.drop_ahead(closed.at) {
            tracing::warn!("Dropped metrics recorded by a clock that was ahead");
            self.lines = MOST_LINES;
            self.save();
        }
        if !self.history.push(closed) {
            return;
        }
        if let Err(error) = self.append(closed) {
            tracing::warn!(%error, "Could not save this computer's metrics");
        }
        if self.history.file(now / HALF) {
            self.save();
        }
    }

    fn append(&mut self, minute: Minute) -> std::io::Result<()> {
        let path = self.dir.join(MINUTES_FILE);
        if self.lines >= MOST_LINES || !path.exists() {
            let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
            let mut lines = Vec::new();
            for minute in &self.history.minutes {
                serde_json::to_writer(&mut lines, minute)?;
                lines.push(b'\n');
            }
            file.write_all(&lines)?;
            file.persist(path).map_err(|error| error.error)?;
            self.lines = self.history.minutes.len();
            return Ok(());
        }
        let mut line = serde_json::to_vec(&minute)?;
        line.push(b'\n');
        std::fs::OpenOptions::new()
            .append(true)
            .open(path)?
            .write_all(&line)?;
        self.lines += 1;
        Ok(())
    }

    fn save(&self) {
        let saved = Saved {
            version: VERSION,
            machine: self.history.machine.clone(),
            halves: self.history.halves.iter().copied().collect(),
        };
        if let Err(error) = save(&self.dir.join(HALVES_FILE), &saved) {
            tracing::warn!(%error, "Could not save this computer's metrics history");
        }
    }
}

/// A new random name for this computer; empty, so unknown, without one.
fn machine() -> String {
    let mut bytes = [0u8; 16];
    match getrandom::fill(&mut bytes) {
        Ok(()) => bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
        Err(_) => String::new(),
    }
}

/// Records what `sample` reads of `source` into `dir`, on a thread that
/// ends with `source`.
pub(crate) fn start<S: Send + Sync + 'static>(
    dir: PathBuf,
    source: &Arc<S>,
    sample: impl Fn(&S) -> Sample + Send + 'static,
) {
    let source: Weak<S> = Arc::downgrade(source);
    let spawned = thread::Builder::new()
        .name("sheprd-metrics".into())
        .spawn(move || {
            if let Some(default) = crate::app::enroll::default_state_dir()
                && let Err(error) = announce(&dir, &default)
            {
                tracing::warn!(%error, "Could not say where this computer's metrics are");
            }
            let mut recorder = Recorder::open(&dir);
            while let Some(source) = source.upgrade() {
                let sample = sample(&source);
                drop(source);
                recorder.record(SystemTime::now(), sample);
                thread::sleep(INTERVAL);
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "Could not start recording this computer's metrics");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
