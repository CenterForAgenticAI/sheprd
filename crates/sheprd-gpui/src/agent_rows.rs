//! Every device's agents as the phone apps list them, for the Mobile Agent
//! View to say the same of each (`sheprd_remote_control::control::agent_rows`).
//!
//! A window holds the transcripts of the chats it opened, and only the
//! screens of the rest, where a chat's composer reads as its latest words.
//! Each device's daemon follows every chat there, so [`AgentRowSets`] holds
//! what each reachable one last answered, by endpoint ID: read again each
//! interval, and soon after an agent there changes state.

mod error;
mod sync;

pub use error::Error;

use crate::device_tags::Daemon;
use gpui::{App, EntityId, Global};
use sheprd_remote_control::control::agent_rows::{AgentRow, AgentRows};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

/// How often a reachable machine is asked over SSH when nothing there
/// changes state.
const REMOTE_INTERVAL: Duration = Duration::from_secs(30);
/// This computer's daemon is a socket away.
const LOCAL_INTERVAL: Duration = Duration::from_secs(5);
/// How long after an agent there changed state a device is asked again: its
/// daemon hears of the change a moment after the window does.
const SETTLE: Duration = Duration::from_secs(1);

/// A device windows can reach now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reached {
    pub(crate) daemon: Daemon,
    /// Differs once any agent there changed state.
    pub(crate) states: u64,
}

/// One device's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Device {
    computer: String,
    rows: HashMap<String, AgentRow>,
}

impl From<AgentRows> for Device {
    fn from(answer: AgentRows) -> Self {
        Self {
            computer: answer.computer,
            rows: answer
                .rows
                .into_iter()
                .map(|row| (row.pane.clone(), row))
                .collect(),
        }
    }
}

/// Every device's rows, by endpoint ID.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sets {
    devices: BTreeMap<String, Device>,
    /// Counts the changes, so a reader can tell cheaply that there was one.
    revision: u64,
}

impl Sets {
    /// The row of the agent in `pane` (`control::favorites`' id for it).
    pub(crate) fn row(&self, device: &str, pane: &str) -> Option<&AgentRow> {
        self.devices.get(device)?.rows.get(pane)
    }

    /// The device's name as phones show it.
    pub(crate) fn computer(&self, device: &str) -> Option<&str> {
        let name = self.devices.get(device)?.computer.as_str();
        (!name.is_empty()).then_some(name)
    }

    /// Replaces a device's rows. Returns whether anything changed.
    fn replace(&mut self, device: &str, rows: Option<Device>) -> bool {
        let changed = match rows {
            Some(rows) if self.devices.get(device) != Some(&rows) => {
                self.devices.insert(device.to_owned(), rows);
                true
            }
            Some(_) => false,
            None => self.devices.remove(device).is_some(),
        };
        self.revision += u64::from(changed);
        changed
    }
}

#[derive(Debug, Default)]
struct Link {
    last: Option<Instant>,
    running: bool,
    /// The agents' states as each window last had them. Kept apart: two
    /// windows may list different agents of one device.
    states: HashMap<EntityId, u64>,
    /// When one first differed since the device was last asked.
    changed: Option<Instant>,
}

impl Link {
    fn due(&self, interval: Duration) -> bool {
        let past = |at: Instant, wait| at.elapsed() >= wait;
        !self.running
            && (self.last.is_none_or(|last| past(last, interval))
                || self.changed.is_some_and(|at| past(at, SETTLE)))
    }
}

#[derive(Default)]
pub(crate) struct AgentRowSets {
    sets: Arc<Sets>,
    links: HashMap<String, Link>,
}

impl Global for AgentRowSets {}

impl AgentRowSets {
    pub(crate) fn install(cx: &mut App) {
        cx.set_global(Self::default());
    }

    /// Installs `device`'s answer, for tests of what draws it.
    #[cfg(test)]
    pub(crate) fn answer_for_tests(cx: &mut App, device: &str, answer: AgentRows) {
        Self::install(cx);
        Self::answered(cx, device, Ok(Some(answer)));
    }

    /// The rows to draw from; none before [`Self::install`], as in tests.
    pub(crate) fn current(cx: &App) -> Arc<Sets> {
        cx.try_global::<Self>()
            .map(|this| this.sets.clone())
            .unwrap_or_default()
    }

    /// Moves with [`Self::current`].
    pub(crate) fn revision(cx: &App) -> u64 {
        cx.try_global::<Self>().map_or(0, |this| this.sets.revision)
    }

    /// Asks each of the devices `window` reaches whose rows are due. Windows
    /// report every poll, so this touches the global only on a change of
    /// state or to ask.
    pub(crate) fn reach(cx: &mut App, window: EntityId, reachable: &BTreeMap<String, Reached>) {
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        let changed: Vec<(&String, u64)> = reachable
            .iter()
            .filter(|(id, reached)| {
                this.links
                    .get(*id)
                    .and_then(|link| link.states.get(&window))
                    != Some(&reached.states)
            })
            .map(|(id, reached)| (id, reached.states))
            .collect();
        if !changed.is_empty() {
            let links = &mut cx.global_mut::<Self>().links;
            for (id, states) in changed {
                let link = links.entry(id.clone()).or_default();
                link.states.insert(window, states);
                link.changed.get_or_insert_with(Instant::now);
            }
        }
        for (id, reached) in reachable {
            let interval = match reached.daemon {
                Daemon::Local => LOCAL_INTERVAL,
                Daemon::Remote(_) => crate::stagger::period(id, REMOTE_INTERVAL),
            };
            let link = cx.global::<Self>().links.get(id);
            if link.is_some_and(|link| link.due(interval)) {
                Self::ask(cx, id.clone(), reached.daemon.clone());
            }
        }
    }

    fn ask(cx: &mut App, id: String, daemon: Daemon) {
        let link = cx.global_mut::<Self>().links.entry(id.clone()).or_default();
        link.running = true;
        link.last = Some(Instant::now());
        link.changed = None;
        let task = cx
            .background_executor()
            .spawn(async move { sync::read(&daemon, &AtomicBool::new(false)) });
        cx.spawn(async move |cx| {
            let answer = task.await;
            cx.update(|cx| Self::answered(cx, &id, answer));
        })
        .detach();
    }

    /// Windows observe the global, so what changed here is drawn.
    fn answered(cx: &mut App, id: &str, answer: Result<Option<AgentRows>, Error>) {
        let this = cx.global_mut::<Self>();
        this.links.entry(id.to_owned()).or_default().running = false;
        let rows = match answer {
            // What was last heard stays until the device answers again.
            Err(error) => {
                tracing::debug!(id, %error, "Could not read a device's agent rows");
                return;
            }
            Ok(rows) => rows.map(Device::from),
        };
        let mut sets = (*this.sets).clone();
        if sets.replace(id, rows) {
            this.sets = Arc::new(sets);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
