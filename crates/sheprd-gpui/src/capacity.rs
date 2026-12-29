//! Each host's CPU and memory over the last 90 days, to tell when a machine
//! needs replacing. The system load workers hand every sample here; each
//! half hour keeps its busy peak (the 95th percentile of its samples), so a
//! short spike does not count but a long afternoon at full load does.
//!
//! The history lives in one store for the whole app, as the workers do,
//! saved to `capacity.json` in the state directory a few minutes after a
//! half hour ends and when the app quits. Hours the app was not running, or
//! a host was not reached, stay empty rather than read as idle.

mod judge;
mod track;

#[cfg(test)]
mod tests;

pub(crate) use crate::control::protocol::hosts::{
    CapacityMetric as Metric, CapacityRange as Range, CapacityReason as Reason,
    CapacityVerdict as Verdict,
};
pub(crate) use judge::{FULL, Judgement, Layout, Page, Series, TIGHT, busy, judge};
pub(crate) use track::{SLOT_SECONDS, Track};

use crate::{state_file, usage::Host};
use gpui::App;
use serde::{Deserialize, Serialize};
use sheprd_client::link::ops::MetricsRange;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const FILE: &str = "capacity.json";
/// 64 hosts of 90 days, with room to spare.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// A closed half hour is saved at most this often, so the hosts that all
/// close one at the same moment are saved together.
const SAVE_EVERY: u64 = 5 * 60;

/// How the Usage section shows the history, kept with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct View {
    #[serde(default)]
    pub page: Page,
    #[serde(default)]
    pub layout: Layout,
    #[serde(default)]
    pub range: Range,
    /// 1 or 6 hours, which take the place of `range`. Kept apart so an older
    /// Sheprd reading this file still finds a range it knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent: Option<MetricsRange>,
    /// The span the Cost and Tokens pages cover.
    #[serde(default)]
    pub span: sheprd_traces::usage::summary::Range,
    /// The span the You page covers.
    #[serde(default)]
    pub you_span: sheprd_traces::habits::Range,
}

impl View {
    /// The range shown.
    pub(crate) fn shown(self) -> MetricsRange {
        self.recent.unwrap_or(match self.range {
            Range::Day => MetricsRange::Day,
            Range::Week => MetricsRange::Week,
            Range::Month => MetricsRange::Month,
            Range::Quarter => MetricsRange::Quarter,
        })
    }

    pub(crate) fn showing(self, shown: MetricsRange) -> Self {
        let range = match shown {
            MetricsRange::Hour | MetricsRange::SixHours => {
                return Self {
                    recent: Some(shown),
                    ..self
                };
            }
            MetricsRange::Day => Range::Day,
            MetricsRange::Week => Range::Week,
            MetricsRange::Month => Range::Month,
            MetricsRange::Quarter => Range::Quarter,
        };
        Self {
            range,
            recent: None,
            ..self
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    view: View,
    #[serde(default)]
    hosts: HashMap<String, Track>,
}

/// Every host's history, by [`key`].
#[derive(Default)]
pub(crate) struct Capacity {
    saved: Saved,
    writer: Option<state_file::Writer<Saved>>,
    /// Whether a closed slot is not saved yet, and when the last save was.
    dirty: bool,
    saved_at: u64,
    quitting: bool,
}

static STORE: OnceLock<Mutex<Capacity>> = OnceLock::new();

/// Whether samples are kept: `record_capacity`, as the windows last set it.
/// Hosts can still be sampled for the status bar or Devices with it off.
static RECORDING: AtomicBool = AtomicBool::new(true);

/// Turns recording on or off; samples taken while off are dropped.
pub(crate) fn set_recording(on: bool) {
    RECORDING.store(on, Ordering::Relaxed);
}

/// The store, once installed; tests and fixtures have none, and record
/// nothing.
fn store() -> Option<MutexGuard<'static, Capacity>> {
    STORE
        .get()
        .map(|store| store.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The half hour `time` falls in.
pub(crate) fn slot(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() / SLOT_SECONDS)
}

/// A host's name in the saved file.
pub(crate) fn key(host: &Host) -> String {
    match host {
        Host::Local => "local".to_owned(),
        Host::Ssh(target) => format!("ssh:{target}"),
        Host::Wsl(distro) => format!("wsl:{distro}"),
        #[cfg(feature = "azure")]
        Host::Azure { account, id } => format!("azure:{account}/{id}"),
        Host::Demo => "demo".to_owned(),
    }
}

/// Records one sample of `host`, on its worker's thread.
pub(crate) fn record(host: &Host, sample: &crate::system_load::Sample, now: SystemTime) {
    if !RECORDING.load(Ordering::Relaxed) {
        return;
    }
    let Some(mut store) = store() else {
        return;
    };
    let memory = sample
        .memory
        .filter(|memory| memory.total > 0)
        .map(|memory| (memory.used as f64 / memory.total as f64 * 100.) as f32);
    store.record(&key(host), sample.cpu, memory, now);
}

/// Reads the store under its lock; None before it is installed.
pub(crate) fn read<T>(read: impl FnOnce(&Capacity) -> T) -> Option<T> {
    store().map(|store| read(&store))
}

/// Keeps how the Usage section shows the history.
pub(crate) fn set_view(view: View) {
    if let Some(mut store) = store()
        && store.saved.view != view
    {
        store.saved.view = view;
        store.save(None);
    }
}

impl Capacity {
    fn path() -> Option<PathBuf> {
        crate::preferences::state_dir().map(|dir| dir.join(FILE))
    }

    /// Reads the saved history before the event loop starts. A missing,
    /// damaged or oversized file starts an empty one, and a host whose
    /// track does not add up is dropped.
    pub(crate) fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let mut saved = state_file::read(&path, MAX_FILE_BYTES)
            .inspect_err(|error| tracing::warn!(%error, "Cannot read the capacity history"))
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .unwrap_or_default();
        saved.hosts.retain(|_, track| track.valid());
        let writer = state_file::Writer::start("capacity", path)
            .inspect_err(|error| tracing::warn!(%error, "The capacity history is not saved"))
            .ok();
        Self {
            saved,
            writer,
            ..Self::default()
        }
    }

    /// Shares the store with the workers, and saves what the open half
    /// hours hold when the app quits.
    pub(crate) fn install(self, cx: &mut App) {
        if STORE.set(Mutex::new(self)).is_err() {
            return;
        }
        cx.on_app_quit(|cx| {
            let writer = store().and_then(|mut store| {
                store.quitting = true;
                let saved = store.saved.clone();
                let writer = store.writer.take();
                if let Some(writer) = &writer {
                    writer.save(saved);
                }
                writer
            });
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    pub(crate) fn record(
        &mut self,
        key: &str,
        cpu: Option<f32>,
        memory: Option<f32>,
        now: SystemTime,
    ) {
        let slot = slot(now);
        let track = match self.saved.hosts.get_mut(key) {
            Some(track) => track,
            None => self.saved.hosts.entry(key.to_owned()).or_default(),
        };
        self.dirty |= track.record(slot, cpu, memory);
        let seconds = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        if self.dirty && seconds.saturating_sub(self.saved_at) >= SAVE_EVERY {
            self.save(Some(seconds));
        }
    }

    /// Hands a copy to the writer, dropping hosts not seen for 90 days.
    fn save(&mut self, at: Option<u64>) {
        if self.quitting {
            return;
        }
        if let Some(at) = at {
            let oldest = (at / SLOT_SECONDS).saturating_sub(track::KEEP);
            self.saved
                .hosts
                .retain(|_, track| track.newest().is_some_and(|newest| newest >= oldest));
            self.saved_at = at;
            self.dirty = false;
        }
        if let Some(writer) = &self.writer {
            writer.save(self.saved.clone());
        }
    }

    pub(crate) fn view(&self) -> View {
        self.saved.view
    }

    pub(crate) fn track(&self, key: &str) -> Option<&Track> {
        self.saved.hosts.get(key)
    }

    #[cfg(test)]
    pub(crate) fn for_test(hosts: impl IntoIterator<Item = (String, Track)>) -> Self {
        Self {
            saved: Saved {
                view: View::default(),
                hosts: hosts.into_iter().collect(),
            },
            ..Self::default()
        }
    }
}
