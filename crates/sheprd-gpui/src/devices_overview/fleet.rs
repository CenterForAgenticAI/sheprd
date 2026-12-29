//! What each device's remote control service recorded of its own agents and
//! load (`metrics.history`), read over the connections Sheprd already has.
//! Every device counts only its own agents and is counted once however many
//! ways this window reaches it, so the fleet's sums hold.
//!
//! A device is asked while something shows its history, once a minute, on a
//! thread of its own: a slow one holds up neither the UI nor another device.

use super::{Device, Link};
use crate::control::protocol::hosts::HostMetrics;
pub(crate) use crate::control::protocol::hosts::{AgentHistory as Agents, MetricsFault as Fault};
use crate::{SheprdWindow, usage::Host};
use gpui::{Context, Task};
use sheprd_client::{
    RemoteHost,
    link::{
        LinkExt as _, ShellLink,
        ops::{Metrics, MetricsHistory, MetricsRange as Range},
    },
};
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How often a device on show is asked again.
const REFRESH: Duration = Duration::from_secs(60);

/// One device over one range.
#[derive(Default)]
struct Read {
    /// The last answer, kept while a later one fails or is awaited.
    metrics: Option<Arc<Metrics>>,
    fault: Option<Fault>,
    ended: Option<Instant>,
    task: Option<Task<()>>,
}

#[derive(Default)]
pub(crate) struct Fleet {
    reads: HashMap<(String, Range), Read>,
    /// The step of the chart under the pointer.
    pub(crate) hovered: Option<usize>,
}

/// The fleet over a range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Totals {
    pub agents: Agents,
    /// Machines with a history, each counted once.
    pub machines: usize,
}

/// The step of `range` that holds `now`, since the epoch.
pub(crate) fn step(range: Range, now: SystemTime) -> u32 {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    u32::try_from(seconds / 60 / u64::from(range.step())).unwrap_or(u32::MAX)
}

/// `values`, which end at step `from`, as they stand when the last step is
/// `to`: an answer some steps old moves left, and leaves the end empty.
pub(crate) fn aligned<T: Copy>(values: &[Option<T>], from: u32, to: u32) -> Vec<Option<T>> {
    let shift = i64::from(to) - i64::from(from);
    (0..values.len())
        .map(|index| {
            let at = i64::try_from(index).ok()?.checked_add(shift)?;
            values.get(usize::try_from(at).ok()?).copied().flatten()
        })
        .collect()
}

fn agents(metrics: &Metrics, last: u32) -> Agents {
    let row = |values: &[Option<u16>]| {
        aligned(values, metrics.last_step, last)
            .into_iter()
            .map(|value| value.map(u32::from))
            .collect()
    };
    Agents {
        working: row(&metrics.working),
        waiting: row(&metrics.waiting),
        working_seconds: metrics.working_seconds,
        waiting_seconds: metrics.waiting_seconds,
    }
}

/// Sums `machines`, leaving out one already counted under another name.
fn sum<'a>(range: Range, last: u32, machines: impl Iterator<Item = &'a Metrics>) -> Totals {
    let mut totals = Totals {
        agents: Agents::empty(range.steps()),
        machines: 0,
    };
    let mut seen = HashSet::new();
    for metrics in machines {
        if metrics.machine.is_empty() || !seen.insert(metrics.machine.as_str()) {
            continue;
        }
        let own = agents(metrics, last);
        for (total, own) in [
            (&mut totals.agents.working, own.working),
            (&mut totals.agents.waiting, own.waiting),
        ] {
            for (total, own) in total.iter_mut().zip(own) {
                if let Some(own) = own {
                    *total = Some(total.unwrap_or(0).saturating_add(own));
                }
            }
        }
        totals.agents.working_seconds += metrics.working_seconds;
        totals.agents.waiting_seconds += metrics.waiting_seconds;
        totals.machines += 1;
    }
    totals
}

/// What names a device's machine among the reads: its host, which sessions
/// on it share. Demo hosts are all one host, so they go by device.
fn key(device: &Device) -> Option<String> {
    match device.host.as_ref()? {
        Host::Demo => Some(format!("demo:{}", device.id)),
        host => Some(crate::capacity::key(host)),
    }
}

/// How `host` is asked; None for one with no shell Sheprd can run this in.
fn link(host: &Host) -> Option<ShellLink> {
    match host {
        Host::Local => Some(ShellLink::local()),
        Host::Ssh(target) => Some(ShellLink::remote(RemoteHost::Ssh(target.clone()))),
        Host::Wsl(distro) => Some(ShellLink::remote(RemoteHost::Wsl(distro.clone()))),
        #[cfg(feature = "azure")]
        Host::Azure { .. } => None,
        Host::Demo => None,
    }
}

fn ask(link: &ShellLink, range: Range) -> Result<Metrics, Fault> {
    let metrics = link.call(&MetricsHistory { range }).map_err(|error| {
        tracing::debug!(%error, "Could not read a device's metrics history");
        if error.unsupported() {
            Fault::Outdated
        } else {
            Fault::Failed
        }
    })?;
    // Another machine wrote it: its charts must have the range's steps.
    let steps = range.steps();
    let whole = metrics.cpu.len() == steps
        && metrics.memory.len() == steps
        && metrics.working.len() == steps
        && metrics.waiting.len() == steps;
    if whole {
        Ok(metrics)
    } else {
        Err(Fault::Failed)
    }
}

/// Made-up history for the demo, the same each time for a device.
fn demo(id: &str, range: Range, now: SystemTime) -> Metrics {
    let seed = id.bytes().fold(7u32, |seed, byte| {
        seed.wrapping_mul(31).wrapping_add(byte.into())
    });
    let last = step(range, now);
    let steps = u32::try_from(range.steps()).unwrap_or(0);
    let wave = |at: u32, period: f32, phase: u32| {
        let turn = (at as f32 / period + (phase % 100) as f32 / 100.) * std::f32::consts::TAU;
        (turn.sin() + 1.) / 2.
    };
    let at = |index: u32| last.saturating_sub(steps - 1 - index);
    let working: Vec<_> = (0..steps)
        .map(|index| Some((wave(at(index), 19., seed) * 4. + wave(at(index), 7., seed / 7)) as u16))
        .collect();
    let waiting: Vec<_> = (0..steps)
        .map(|index| Some((wave(at(index), 11., seed / 3) * 2.2) as u16))
        .collect();
    let load = |base: f32, reach: f32, period: f32| {
        (0..steps)
            .map(|index| Some((base + reach * wave(at(index), period, seed / 5)) as u8))
            .collect()
    };
    let seconds = |values: &[Option<u16>]| {
        let agents: u64 = values.iter().flatten().map(|value| u64::from(*value)).sum();
        agents * u64::from(range.step()) * 40
    };
    Metrics {
        machine: id.to_owned(),
        last_step: last,
        cpu: load(18., 55., 19.),
        memory: load(42., 18., 41.),
        working_seconds: seconds(&working),
        waiting_seconds: seconds(&waiting),
        working,
        waiting,
    }
}

impl Fleet {
    /// Whether a device is being asked for `range`.
    pub(crate) fn reading(&self, range: Range) -> bool {
        self.reads
            .iter()
            .any(|((_, of), read)| *of == range && read.task.is_some())
    }

    fn read(&self, device: &Device, range: Range) -> Option<&Read> {
        self.reads.get(&(key(device)?, range))
    }

    pub(crate) fn metrics(&self, device: &Device, range: Range) -> Option<&Metrics> {
        self.read(device, range)?.metrics.as_deref()
    }

    pub(crate) fn fault(&self, device: &Device, range: Range) -> Option<Fault> {
        self.read(device, range)?.fault
    }

    /// `device`'s agents over the range ending at step `last`.
    pub(crate) fn agents(&self, device: &Device, range: Range, last: u32) -> Option<Agents> {
        Some(agents(self.metrics(device, range)?, last))
    }

    pub(crate) fn totals(&self, devices: &[Device], range: Range, last: u32) -> Totals {
        let machines = devices
            .iter()
            .filter_map(|device| self.metrics(device, range));
        sum(range, last, machines)
    }

    /// Every device with a host, for `sheprd metrics`.
    pub(crate) fn hosts(&self, devices: &[Device], range: Range, last: u32) -> Vec<HostMetrics> {
        let mut seen: HashMap<&str, &str> = HashMap::new();
        devices
            .iter()
            .filter(|device| device.host.is_some())
            .map(|device| {
                let metrics = self.metrics(device, range);
                let machine = metrics.map(|metrics| metrics.machine.as_str());
                let same_as = machine
                    .filter(|machine| !machine.is_empty())
                    .and_then(|machine| match seen.entry(machine) {
                        Entry::Occupied(first) => Some((*first.get()).to_owned()),
                        Entry::Vacant(first) => {
                            first.insert(&device.label);
                            None
                        }
                    });
                let load = |values: fn(&Metrics) -> &Vec<Option<u8>>| {
                    metrics.map_or_else(Vec::new, |metrics| {
                        aligned(values(metrics), metrics.last_step, last)
                    })
                };
                HostMetrics {
                    id: device.id.clone(),
                    host: device.label.clone(),
                    online: device.link == Link::Online,
                    same_as,
                    fault: self.fault(device, range),
                    agents: metrics.map(|metrics| agents(metrics, last)),
                    cpu: load(|metrics| &metrics.cpu),
                    memory: load(|metrics| &metrics.memory),
                }
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn set(&mut self, device: &Device, range: Range, answer: Result<Metrics, Fault>) {
        let key = key(device).unwrap_or_default();
        self.settle((key, range), answer);
    }

    fn settle(&mut self, key: (String, Range), answer: Result<Metrics, Fault>) {
        let read = self.reads.entry(key).or_default();
        read.task = None;
        read.ended = Some(Instant::now());
        match answer {
            Ok(metrics) => {
                read.metrics = Some(Arc::new(metrics));
                read.fault = None;
            }
            Err(fault) => read.fault = Some(fault),
        }
    }
}

impl SheprdWindow {
    /// Asks every connected device not asked within the minute, or each one
    /// when `force`d. One already being asked is left to answer.
    pub(crate) fn read_fleet_metrics(&mut self, range: Range, force: bool, cx: &mut Context<Self>) {
        // Fixtures install no capacity store, and ask no machine either.
        if crate::capacity::read(|_| ()).is_none() {
            return;
        }
        let devices = self.overview_devices();
        let kept: HashSet<String> = devices.iter().filter_map(key).collect();
        let fleet = &mut self.devices_overview.fleet;
        fleet.reads.retain(|(host, _), _| kept.contains(host));
        // What was settled without a wait shows at once.
        let mut settled = false;
        for device in devices.iter().filter(|device| device.link == Link::Online) {
            let (Some(host), Some(key)) = (device.host.as_ref(), key(device)) else {
                continue;
            };
            let slot = (key, range);
            let read = fleet.reads.entry(slot.clone()).or_default();
            let due = force || read.ended.is_none_or(|ended| ended.elapsed() >= REFRESH);
            if read.task.is_some() || !due {
                continue;
            }
            if crate::demo::active() {
                fleet.settle(slot, Ok(demo(&device.id, range, SystemTime::now())));
                settled = true;
                continue;
            }
            let Some(link) = link(host) else {
                fleet.settle(slot, Err(Fault::Outdated));
                settled = true;
                continue;
            };
            let (sender, receiver) = async_channel::bounded(1);
            let spawned = std::thread::Builder::new()
                .name("fleet-metrics".into())
                .spawn(move || {
                    // The window may have closed meanwhile.
                    let _ = sender.send_blocking(ask(&link, range));
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "Could not start reading a device's metrics");
                fleet.settle(slot, Err(Fault::Failed));
                settled = true;
                continue;
            }
            read.task = Some(cx.spawn(async move |this, cx| {
                let answer = receiver.recv().await.unwrap_or(Err(Fault::Failed));
                let _ = this.update(cx, |this, cx| {
                    this.devices_overview.fleet.settle(slot, answer);
                    this.poll_machines(true);
                    cx.notify();
                });
            }));
        }
        if settled {
            self.poll_machines(true);
            cx.notify();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn metrics(machine: &str, last: u32, working: &[(usize, u16)]) -> Metrics {
        let steps = Range::Hour.steps();
        let mut metrics = Metrics {
            machine: machine.to_owned(),
            last_step: last,
            cpu: vec![None; steps],
            memory: vec![None; steps],
            working: vec![None; steps],
            waiting: vec![None; steps],
            working_seconds: 60,
            waiting_seconds: 30,
        };
        for (from_end, count) in working {
            metrics.working[steps - 1 - from_end] = Some(*count);
        }
        metrics
    }

    #[test]
    fn an_older_answer_moves_left_to_its_own_time() {
        let values = [Some(1), Some(2), Some(3)];
        assert_eq!(aligned(&values, 10, 10), values);
        assert_eq!(aligned(&values, 10, 11), [Some(2), Some(3), None]);
        assert_eq!(aligned(&values, 10, 13), [None; 3]);
        // A clock ahead of this one keeps what this one's time covers.
        assert_eq!(aligned(&values, 11, 10), [None, Some(1), Some(2)]);
    }

    #[test]
    fn a_machine_reached_two_ways_counts_once() {
        let studio = metrics("a", 100, &[(0, 2), (1, 5)]);
        let laptop = metrics("b", 99, &[(0, 3)]);
        let nameless = metrics("", 100, &[(0, 9)]);
        let machines = [&studio, &laptop, &studio, &nameless];
        let totals = sum(Range::Hour, 100, machines.into_iter());
        assert_eq!(totals.machines, 2);
        assert_eq!(totals.agents.working_seconds, 120);
        assert_eq!(totals.agents.working[57..], [None, Some(8), Some(2)]);
        assert_eq!(totals.agents.peak(), 8);
    }

    fn device(name: &str) -> Device {
        let mut device = Device::for_test(name, Link::Online, &[]);
        device.host = Some(Host::Ssh(name.into()));
        device
    }

    #[test]
    fn a_host_under_a_second_name_says_which_it_is() {
        let mut fleet = Fleet::default();
        let devices = ["m4max", "m5max.local", "old"].map(device);
        for device in &devices[..2] {
            fleet.set(device, Range::Hour, Ok(metrics("a", 100, &[(0, 2)])));
        }
        fleet.set(&devices[2], Range::Hour, Err(Fault::Outdated));
        let hosts = fleet.hosts(&devices, Range::Hour, 100);
        assert_eq!(hosts[0].same_as, None);
        assert_eq!(hosts[1].same_as.as_deref(), Some(devices[0].label.as_str()));
        assert_eq!(
            (hosts[2].fault, &hosts[2].agents),
            (Some(Fault::Outdated), &None)
        );
        assert_eq!(fleet.totals(&devices, Range::Hour, 100).machines, 1);
    }

    #[test]
    fn a_failed_read_keeps_the_last_answer() {
        let mut fleet = Fleet::default();
        let device = device("studio");
        fleet.set(&device, Range::Hour, Ok(metrics("a", 1, &[(0, 1)])));
        fleet.set(&device, Range::Hour, Err(Fault::Failed));
        assert!(fleet.metrics(&device, Range::Hour).is_some());
        assert_eq!(fleet.fault(&device, Range::Hour), Some(Fault::Failed));
        assert!(fleet.metrics(&device, Range::Day).is_none());
    }

    #[test]
    fn the_demo_fills_every_step() {
        for range in Range::ALL {
            let metrics = demo("build-box", range, SystemTime::now());
            assert_eq!(metrics.working.len(), range.steps());
            assert_eq!(metrics.cpu.iter().flatten().count(), range.steps());
        }
    }
}
