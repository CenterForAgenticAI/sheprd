//! Every window's counts as one, and what adds up while the app runs.

use super::count::{App, Counted, Device, Plans, STATES};
use crate::system_load::Sample;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    time::{Duration, Instant},
};

/// The longest gap between counts that adds agent time: past it the app was
/// asleep or stopped, and nobody knows what the agents did.
const GAP: Duration = Duration::from_secs(60);

/// The numbers a scrape reads.
#[derive(Clone, Debug, Default)]
pub(super) struct Tally {
    /// Seconds agents spent in each state.
    pub agent_seconds: [f64; STATES.len()],
    /// Agents that entered each state from another.
    pub agent_changes: [u64; STATES.len()],
    pub app: App,
    pub devices: Vec<Device>,
    /// Every kind of agent seen since the exporter started, so one that
    /// leaves reads 0 rather than going missing.
    pub kinds: BTreeSet<&'static str>,
    pub load: Option<Sample>,
    pub plans: Plans,
    pub windows: usize,
}

/// What the app keeps between counts.
#[derive(Default)]
pub(super) struct Totals {
    agent_seconds: [f64; STATES.len()],
    agent_changes: [u64; STATES.len()],
    kinds: BTreeSet<&'static str>,
    /// Each agent's last state, by device, backend and pane.
    agents: HashMap<(String, usize, String), usize>,
    at: Option<Instant>,
}

impl Totals {
    pub fn merge<'a>(
        &mut self,
        windows: impl IntoIterator<Item = (Instant, &'a Counted)>,
        app: App,
        now: Instant,
    ) -> Tally {
        let mut windows: Vec<_> = windows.into_iter().collect();
        // The newest count of a device wins, but one that reaches it beats
        // one that does not: each window has a connection of its own.
        windows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let mut devices: BTreeMap<&str, &Device> = BTreeMap::new();
        let mut plans = Plans::default();
        let mut load = None;
        for (_, counted) in &windows {
            for (id, device) in &counted.devices {
                let kept = devices.entry(id).or_insert(device);
                if device.online() && !kept.online() {
                    *kept = device;
                }
            }
            load = load.or(counted.load);
            if counted.plans.updated > plans.updated {
                plans = counted.plans.clone();
            }
        }
        self.follow(&devices, now);
        Tally {
            agent_seconds: self.agent_seconds,
            agent_changes: self.agent_changes,
            app,
            devices: devices.into_values().cloned().collect(),
            kinds: self.kinds.clone(),
            load,
            plans,
            windows: windows.len(),
        }
    }

    fn follow(&mut self, devices: &BTreeMap<&str, &Device>, now: Instant) {
        let gap = self
            .at
            .replace(now)
            .map(|at| now.saturating_duration_since(at))
            .filter(|gap| *gap <= GAP)
            .unwrap_or_default()
            .as_secs_f64();
        let mut agents = HashMap::new();
        for (id, device) in devices {
            for agent in &device.agents {
                self.kinds.insert(agent.kind);
                let key = ((*id).to_owned(), agent.backend, agent.pane.clone());
                // An agent first seen now spent no known time in its state,
                // and entered it at no known moment.
                if let Some(before) = self.agents.get(&key) {
                    self.agent_seconds[*before] += gap;
                    if *before != agent.state {
                        self.agent_changes[agent.state] += 1;
                    }
                }
                agents.insert(key, agent.state);
            }
        }
        self.agents = agents;
    }
}
