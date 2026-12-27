//! What one window counts from what it already holds, and what the app holds
//! for all of them.

use crate::{
    browser::{Location, Store},
    devices_overview::Link,
    icons::AgentIcon,
    state::LiveState,
    system_load::Sample,
    usage::Host,
    window::SheprdWindow,
};
use sheprd_client::{ConnectTarget, protocol::AgentStatus};
use sheprd_session::Keeper;
use sheprd_usage::model::Kind;
use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

/// Agents' states, in [`state`]'s order.
pub(super) const STATES: [&str; 5] = ["blocked", "done", "idle", "unknown", "working"];
/// Who keeps a workspace, in [`backend`]'s order.
pub(super) const BACKENDS: [&str; 2] = ["app", "herdr1"];
/// Whether a device can be reached, in [`link`]'s order.
pub(super) const LINKS: [&str; 4] = ["connecting", "disabled", "offline", "online"];
/// What an app tab shows, in [`page`]'s order.
pub(super) const PAGES: [&str; 7] = [
    "app", "blank", "file", "machine", "review", "terminal", "web",
];

pub(super) fn state(status: AgentStatus) -> usize {
    match status {
        AgentStatus::Blocked => 0,
        AgentStatus::Done => 1,
        AgentStatus::Idle => 2,
        AgentStatus::Unknown => 3,
        AgentStatus::Working => 4,
    }
}

pub(super) fn backend(keeper: Keeper) -> usize {
    match keeper {
        Keeper::App => 0,
        Keeper::Herdr1 => 1,
    }
}

fn link(link: Link) -> usize {
    match link {
        Link::Connecting => 0,
        Link::Disabled => 1,
        Link::Offline => 2,
        Link::Online => 3,
    }
}

fn page(location: Option<&Location>) -> usize {
    match location {
        Some(Location::Orchestrator { .. } | Location::Devices | Location::DemoJournal) => 0,
        None => 1,
        Some(Location::Local { .. } | Location::HostFile { .. } | Location::Code { .. }) => 2,
        Some(Location::Machine { .. } | Location::RemoteMachine { .. }) => 3,
        Some(Location::Review { .. }) => 4,
        Some(Location::CoreTerminal { .. }) => 5,
        Some(Location::Web { .. }) => 6,
    }
}

/// One agent: where it runs, for following it between counts and never for a
/// label, and what the labels say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Agent {
    pub pane: String,
    pub backend: usize,
    pub kind: &'static str,
    pub state: usize,
}

/// One device, by backend where that applies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Device {
    pub local: bool,
    pub link: usize,
    pub agents: Vec<Agent>,
    pub tabs: [usize; 2],
    pub workspaces: [usize; 2],
    pub worktrees: [usize; 2],
}

impl Device {
    pub fn online(&self) -> bool {
        LINKS[self.link] == "online"
    }
}

/// How much of one plan's window is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Plan {
    /// A share, 0 to 1.
    pub used: f64,
    /// Unix seconds.
    pub resets_at: Option<f64>,
}

/// This computer's plans, as read at `updated`, in Unix seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Plans {
    pub updated: Option<f64>,
    /// By provider, then window.
    pub windows: BTreeMap<(&'static str, &'static str), Plan>,
}

/// What one window counted.
#[derive(Clone, Debug, Default)]
pub(super) struct Counted {
    /// By endpoint, which every window names alike.
    pub devices: BTreeMap<String, Device>,
    pub load: Option<Sample>,
    pub plans: Plans,
}

/// What the app holds once for all its windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct App {
    pub keep_awake: bool,
    /// Seconds.
    pub latency: Option<f64>,
    /// A share, 0 to 1.
    pub loss: Option<f64>,
    pub pages: [usize; PAGES.len()],
    pub phones_connected: usize,
    pub phones_paired: Option<usize>,
    pub remote_running: bool,
}

impl App {
    pub fn read(cx: &gpui::App) -> Self {
        let mut pages = [0; PAGES.len()];
        for tab in cx.try_global::<Store>().into_iter().flat_map(Store::tabs) {
            pages[page(tab.location.as_ref())] += 1;
        }
        let network = crate::network_quality::reading(cx);
        Self {
            keep_awake: matches!(crate::caffeine::cup(cx), crate::caffeine::Cup::On(_)),
            latency: network
                .and_then(crate::network_quality::Reading::latency)
                .map(|latency| latency.as_secs_f64()),
            loss: network
                .and_then(crate::network_quality::Reading::loss_percent)
                .map(|percent| f64::from(percent) / 100.),
            pages,
            phones_connected: crate::remote::Supervisor::connected(cx),
            phones_paired: crate::remote::Supervisor::devices(cx).map(<[_]>::len),
            remote_running: matches!(
                crate::remote::Supervisor::health(cx),
                crate::remote::Health::Running(_)
            ),
        }
    }
}

pub(super) fn unix(time: SystemTime) -> Option<f64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|since| since.as_secs_f64())
}

/// The windows every plan may have. One a service names itself has no label:
/// its name can be anything.
fn window(kind: &Kind) -> Option<&'static str> {
    match kind {
        Kind::Session => Some("session"),
        Kind::Daily => Some("daily"),
        Kind::Weekly => Some("weekly"),
        Kind::Monthly => Some("monthly"),
        Kind::Named(_) => None,
    }
}

/// Where a provider has several limits of one length, the fullest counts.
pub(super) fn plans(usage: &sheprd_usage::Usage) -> Plans {
    let Some(entry) = usage.entry(&Host::Local) else {
        return Plans::default();
    };
    let mut plans = Plans {
        updated: entry.updated.and_then(unix),
        windows: BTreeMap::new(),
    };
    for report in entry
        .readings
        .iter()
        .filter_map(|reading| reading.report.as_ref())
    {
        for limit in &report.windows {
            let Some(window) = window(&limit.kind) else {
                continue;
            };
            let plan = Plan {
                used: f64::from(limit.used) / 100.,
                resets_at: limit.resets_at.and_then(unix),
            };
            let kept = plans
                .windows
                .entry((report.provider.id(), window))
                .or_insert(plan);
            if plan.used > kept.used {
                *kept = plan;
            }
        }
    }
    plans
}

impl SheprdWindow {
    pub(super) fn count_for_prometheus(&self, _: &gpui::App) -> Counted {
        let devices = (0..self.endpoints.len())
            .map(|index| (self.endpoints[index].id.clone(), self.count_device(index)))
            .collect();
        Counted {
            devices,
            load: self
                .system_load
                .get(&Host::Local)
                .and_then(|reading| reading.latest().copied()),
            plans: plans(&self.usage),
        }
    }

    fn count_device(&self, index: usize) -> Device {
        let endpoint = &self.endpoints[index];
        let live: &LiveState = if index == self.selected_endpoint {
            &self.live
        } else {
            &endpoint.live
        };
        let sessions = self.sessions(index);
        let reached = crate::devices_overview::online_tally(endpoint, live, &sessions).is_some();
        let mut device = Device {
            local: matches!(
                endpoint.connection.target,
                ConnectTarget::Local | ConnectTarget::Session { .. } | ConnectTarget::Socket(_)
            ),
            link: link(Link::of(endpoint.enabled, reached, live)),
            ..Device::default()
        };
        // What an unreachable device last said is not what it runs now.
        if !reached {
            return device;
        }
        for (keeper, session) in sessions.keyed() {
            let backend = backend(keeper);
            device.workspaces[backend] += session.workspaces.len();
            for workspace in &session.workspaces {
                device.tabs[backend] += workspace.tabs.len();
                device.worktrees[backend] +=
                    usize::from(workspace.worktree.as_ref().is_some_and(|tree| tree.linked));
            }
            device
                .agents
                .extend(session.agents.iter().map(|agent| Agent {
                    pane: agent.pane.clone(),
                    backend,
                    kind: AgentIcon::from_identity(agent.identity.as_deref()).label(),
                    state: state(agent.status),
                }));
        }
        device
    }
}
