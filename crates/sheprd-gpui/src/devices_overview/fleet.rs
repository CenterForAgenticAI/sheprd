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
#[cfg(feature = "cloud")]
use sheprd_client::{
    CloudProvider,
    link::{CommandLink, Run},
};
use sheprd_client::{
    ConnectTarget, RemoteHost,
    link::{
        Link as HostLink, LinkExt as _, ShellLink,
        ops::{Metrics, MetricsHistory, MetricsRange as Range},
    },
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(feature = "cloud")]
use std::{io, sync::atomic::AtomicBool};

/// How often a device on show is asked again.
const REFRESH: Duration = Duration::from_secs(60);
/// A cloud machine is asked less: each time may take the provider a sign-in.
#[cfg(feature = "cloud")]
const CLOUD_REFRESH: Duration = Duration::from_secs(5 * 60);

/// One device over one range.
#[derive(Default)]
struct Read {
    /// The last answer, kept while a later one fails or is awaited.
    metrics: Option<Arc<Metrics>>,
    fault: Option<Fault>,
    /// When `metrics` came.
    answered: Option<Instant>,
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
    // An old answer's time leaves the range with its steps.
    let seconds = |values: &[Option<u32>]| {
        let steps = aligned(values, metrics.last_step, last);
        steps.into_iter().flatten().map(u64::from).sum()
    };
    Agents {
        working: row(&metrics.working),
        waiting: row(&metrics.waiting),
        working_seconds: seconds(&metrics.working_seconds),
        waiting_seconds: seconds(&metrics.waiting_seconds),
    }
}

/// Sums `machines`, each listed once.
fn sum<'a>(range: Range, last: u32, machines: impl Iterator<Item = &'a Metrics>) -> Totals {
    let mut totals = Totals {
        agents: Agents::empty(range.steps()),
        machines: 0,
    };
    for metrics in machines {
        let own = agents(metrics, last);
        if !own.recorded() {
            continue;
        }
        totals.agents.working_seconds += own.working_seconds;
        totals.agents.waiting_seconds += own.waiting_seconds;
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
        totals.machines += 1;
    }
    totals
}

/// What names a device's machine among the reads: its host, which sessions
/// on it share. Demo hosts are all one host, so they go by device, as does a
/// socket path, which may forward any computer's daemon. None for a device
/// with no machine to ask.
pub(crate) fn key(device: &Device) -> Option<String> {
    match (&device.target, device.host.as_ref()) {
        (ConnectTarget::Socket(_), _) => Some(format!("socket:{}", device.id)),
        #[cfg(feature = "cloud")]
        (
            ConnectTarget::Cloud {
                provider,
                account,
                id,
                ..
            },
            _,
        ) => Some(format!("{}:{account}/{id}", provider.key())),
        (_, Some(Host::Demo)) => Some(format!("demo:{}", device.id)),
        (_, host) => host.map(crate::capacity::key),
    }
}

fn refresh(device: &Device) -> Duration {
    match device.target {
        #[cfg(feature = "cloud")]
        ConnectTarget::Cloud { .. } => CLOUD_REFRESH,
        _ => REFRESH,
    }
}

/// Hands `run` the command that reaches a cloud machine. Azure's leaves a
/// machine that stopped as it is and does not hold off its auto-stop; the
/// others are the ones their connections use.
#[cfg(feature = "cloud")]
fn cloud_command(
    provider: CloudProvider,
    account: &str,
    id: &str,
    run: &mut Run<'_>,
) -> io::Result<()> {
    #[cfg(feature = "azure")]
    if provider == CloudProvider::Azure {
        #[cfg(unix)]
        {
            run(crate::azure::monitor_command(account, id).map_err(io::Error::other)?);
            return Ok(());
        }
        #[cfg(not(unix))]
        return Err(io::ErrorKind::Unsupported.into());
    }
    sheprd_remote::cloud::with_command(provider, account, id, &AtomicBool::new(false), run)
}

/// How `device` is asked, or why it cannot be.
fn link(device: &Device) -> Result<Box<dyn HostLink>, Fault> {
    match &device.target {
        // This computer's history must not show under another one's name.
        ConnectTarget::Socket(_) => return Err(Fault::Unidentified),
        #[cfg(feature = "cloud")]
        ConnectTarget::Cloud {
            provider,
            account,
            id,
            ..
        } => {
            let (provider, account, id) = (*provider, account.clone(), id.clone());
            let name = key(device).unwrap_or_default();
            return Ok(Box::new(CommandLink::new(name, move |run| {
                cloud_command(provider, &account, &id, run)
            })));
        }
        _ => {}
    }
    Ok(Box::new(match &device.host {
        Some(Host::Local) => ShellLink::local(),
        Some(Host::Ssh(target)) => ShellLink::remote(RemoteHost::Ssh(target.clone())),
        Some(Host::Wsl(distro)) => ShellLink::remote(RemoteHost::Wsl(distro.clone())),
        _ => return Err(Fault::Failed),
    }))
}

fn ask(link: &dyn HostLink, range: Range) -> Result<Metrics, Fault> {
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
        && metrics.waiting.len() == steps
        && metrics.working_seconds.len() == steps
        && metrics.waiting_seconds.len() == steps;
    if !whole {
        return Err(Fault::Failed);
    }
    if metrics.machine.is_empty() {
        return Err(Fault::Unrecorded);
    }
    Ok(metrics)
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
        let spent = |value: u16| u32::from(value) * range.step() * 40;
        values.iter().map(|value| value.map(spent)).collect()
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
        let counted = self.counted(devices, range);
        sum(range, last, counted.values().map(|(_, metrics)| *metrics))
    }

    /// Each machine once, under the device with the newest answer: one it is
    /// no longer reached by must not hide what it does now.
    fn counted<'a>(
        &'a self,
        devices: &'a [Device],
        range: Range,
    ) -> HashMap<&'a str, (&'a Device, &'a Metrics)> {
        let mut newest: HashMap<&str, (Option<Instant>, &Device, &Metrics)> = HashMap::new();
        for device in devices {
            let Some(read) = self.read(device, range) else {
                continue;
            };
            let Some(metrics) = read.metrics.as_deref() else {
                continue;
            };
            let own = (read.answered, device, metrics);
            newest
                .entry(metrics.machine.as_str())
                .and_modify(|held| {
                    if own.0 > held.0 {
                        *held = own;
                    }
                })
                .or_insert(own);
        }
        newest
            .into_iter()
            .map(|(machine, (_, device, metrics))| (machine, (device, metrics)))
            .collect()
    }

    /// Every device with a machine, for `sheprd metrics`.
    pub(crate) fn hosts(&self, devices: &[Device], range: Range, last: u32) -> Vec<HostMetrics> {
        let counted = self.counted(devices, range);
        devices
            .iter()
            .filter(|device| key(device).is_some())
            .map(|device| {
                let metrics = self.metrics(device, range);
                let same_as = metrics
                    .and_then(|metrics| counted.get(metrics.machine.as_str()))
                    .filter(|(other, _)| other.id != device.id)
                    .map(|(other, _)| other.label.clone());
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
                read.answered = read.ended;
                read.fault = None;
            }
            Err(fault) => read.fault = Some(fault),
        }
    }
}

impl SheprdWindow {
    /// Asks every connected device not asked lately, or each one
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
            let Some(key) = key(device) else {
                continue;
            };
            // Asking a container just suspended would start it again.
            let endpoint = self.endpoints.get(device.index);
            if endpoint.is_some_and(|endpoint| endpoint.suspended()) {
                continue;
            }
            let slot = (key, range);
            let read = fleet.reads.entry(slot.clone()).or_default();
            let due = force
                || read
                    .ended
                    .is_none_or(|ended| ended.elapsed() >= refresh(device));
            if read.task.is_some() || !due {
                continue;
            }
            if crate::demo::active() {
                fleet.settle(slot, Ok(demo(&device.id, range, SystemTime::now())));
                settled = true;
                continue;
            }
            let link = match link(device) {
                Ok(link) => link,
                Err(fault) => {
                    fleet.settle(slot, Err(fault));
                    settled = true;
                    continue;
                }
            };
            let (sender, receiver) = async_channel::bounded(1);
            let spawned = std::thread::Builder::new()
                .name("fleet-metrics".into())
                .spawn(move || {
                    // The window may have closed meanwhile.
                    let _ = sender.send_blocking(ask(link.as_ref(), range));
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
            working_seconds: vec![None; steps],
            waiting_seconds: vec![None; steps],
        };
        for (from_end, count) in working {
            metrics.working[steps - 1 - from_end] = Some(*count);
            metrics.working_seconds[steps - 1 - from_end] = Some(60 * u32::from(*count));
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
    fn machines_add_up_step_by_step() {
        let studio = metrics("a", 100, &[(0, 2), (1, 5)]);
        let laptop = metrics("b", 99, &[(0, 3)]);
        let totals = sum(Range::Hour, 100, [&studio, &laptop].into_iter());
        assert_eq!(totals.machines, 2);
        assert_eq!(totals.agents.working_seconds, 600);
        assert_eq!(totals.agents.working[57..], [None, Some(8), Some(2)]);
        assert_eq!(totals.agents.peak(), 8);
    }

    #[test]
    fn an_old_answers_time_leaves_with_its_steps() {
        let old = metrics("a", 100, &[(0, 2), (59, 5)]);
        let later = sum(Range::Hour, 101, [&old].into_iter());
        assert_eq!(later.agents.working_seconds, 120);
        let gone = sum(Range::Hour, 160, [&old].into_iter());
        assert_eq!((gone.machines, gone.agents.working_seconds), (0, 0));
    }

    #[test]
    fn the_newest_answer_counts_for_a_machine_with_two_names() {
        let mut fleet = Fleet::default();
        let devices = ["m4max", "m5max.local"].map(device);
        fleet.set(&devices[0], Range::Hour, Ok(metrics("a", 100, &[(0, 2)])));
        std::thread::sleep(Duration::from_millis(2));
        fleet.set(&devices[1], Range::Hour, Ok(metrics("a", 170, &[(0, 7)])));
        let totals = fleet.totals(&devices, Range::Hour, 170);
        assert_eq!((totals.machines, totals.agents.peak()), (1, 7));
        let hosts = fleet.hosts(&devices, Range::Hour, 170);
        assert_eq!(hosts[0].same_as.as_deref(), Some(devices[1].label.as_str()));
        assert_eq!(hosts[1].same_as, None);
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
        let same = hosts.iter().filter(|host| host.same_as.is_some());
        assert_eq!(same.count(), 1);
        assert_eq!(
            (hosts[2].fault, &hosts[2].agents),
            (Some(Fault::Outdated), &None)
        );
        assert_eq!(fleet.totals(&devices, Range::Hour, 100).machines, 1);
    }

    #[test]
    fn a_socket_path_never_shows_this_computers_history() {
        let mut fleet = Fleet::default();
        let mut devices = ["here", "forwarded"].map(device);
        for device in &mut devices {
            device.host = Some(Host::Local);
        }
        devices[1].target = ConnectTarget::Socket("/tmp/forwarded.sock".into());
        assert!(link(&devices[0]).is_ok());
        assert_eq!(link(&devices[1]).err(), Some(Fault::Unidentified));
        fleet.set(&devices[0], Range::Hour, Ok(metrics("a", 100, &[(0, 2)])));
        assert!(fleet.metrics(&devices[1], Range::Hour).is_none());
        let hosts = fleet.hosts(&devices, Range::Hour, 100);
        assert_eq!((&hosts[1].agents, &hosts[1].same_as), (&None, &None));
    }

    #[cfg(feature = "cloud")]
    #[test]
    fn every_clouds_machine_is_asked_through_its_providers_command() {
        let mut fleet = Fleet::default();
        for &provider in CloudProvider::ALL {
            let mut device = device("vm");
            device.target = ConnectTarget::Cloud {
                provider,
                account: "lab".into(),
                id: "vm".into(),
                machine: "vm".into(),
                session: "default".into(),
            };
            // Only Azure's load is sampled, and so has a host.
            device.host = None;
            let name = format!("{}:lab/vm", provider.key());
            let link = link(&device).ok().unwrap();
            assert_eq!(link.via(), sheprd_client::link::Via::Cloud(name));
            fleet.set(&device, Range::Hour, Ok(metrics("a", 100, &[(0, 2)])));
            let hosts = fleet.hosts(std::slice::from_ref(&device), Range::Hour, 100);
            assert!(hosts[0].agents.is_some());
            assert_eq!(refresh(&device), CLOUD_REFRESH);
            assert_eq!(fleet.totals(&[device], Range::Hour, 100).machines, 1);
        }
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
