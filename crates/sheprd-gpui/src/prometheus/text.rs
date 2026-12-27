//! The Prometheus text format, version 0.0.4.

use super::{
    count::{BACKENDS, LINKS, PAGES, STATES},
    tally::Tally,
};
use std::fmt::{Display, Write as _};

/// `local` for this computer's daemons, `remote` for any other device.
const LOCATIONS: [&str; 2] = ["local", "remote"];

/// Text being written, one family at a time. Writing to a `String` cannot
/// fail, so its results are dropped.
#[derive(Default)]
pub(super) struct Text(String);

impl Text {
    pub fn into_string(self) -> String {
        self.0
    }

    fn family(&mut self, name: &str, kind: &str, help: &str) {
        let _ = writeln!(self.0, "# HELP {name} {help}\n# TYPE {name} {kind}");
    }

    fn sample(&mut self, name: &str, labels: &[(&str, &str)], value: impl Display) {
        self.0.push_str(name);
        for (index, (label, value)) in labels.iter().enumerate() {
            let open = if index == 0 { '{' } else { ',' };
            let _ = write!(self.0, "{open}{label}=\"{value}\"");
        }
        if !labels.is_empty() {
            self.0.push('}');
        }
        let _ = writeln!(self.0, " {value}");
    }

    pub fn gauge(&mut self, name: &str, help: &str, value: impl Display) {
        self.family(name, "gauge", help);
        self.sample(name, &[], value);
    }

    pub fn counter(&mut self, name: &str, help: &str, value: impl Display) {
        self.family(name, "counter", help);
        self.sample(name, &[], value);
    }

    /// A gauge that is left out while its value is not known.
    fn known(&mut self, name: &str, help: &str, value: Option<impl Display>) {
        if let Some(value) = value {
            self.gauge(name, help, value);
        }
    }
}

pub(super) fn render(tally: &Tally) -> String {
    let mut text = Text::default();
    text.family("sheprd_build_info", "gauge", "The app's version.");
    text.sample(
        "sheprd_build_info",
        &[("version", env!("CARGO_PKG_VERSION"))],
        1,
    );
    text.gauge("sheprd_windows", "Windows open.", tally.windows);
    devices(&mut text, tally);
    agents(&mut text, tally);
    app(&mut text, tally);
    plans(&mut text, tally);
    host(&mut text, tally);
    text.into_string()
}

fn devices(text: &mut Text, tally: &Tally) {
    let name = "sheprd_devices";
    text.family(
        name,
        "gauge",
        "Devices this app lists, by whether they can be reached.",
    );
    for (local, location) in [true, false].into_iter().zip(LOCATIONS) {
        for (link, state) in LINKS.iter().enumerate() {
            let count = tally
                .devices
                .iter()
                .filter(|d| d.local == local && d.link == link);
            text.sample(
                name,
                &[("location", location), ("state", state)],
                count.count(),
            );
        }
    }
    type Counts = fn(&super::count::Device) -> [usize; 2];
    let families: [(&str, &str, Counts); 3] = [
        (
            "sheprd_workspaces",
            "Workspaces open on reachable devices, by who keeps them.",
            |d| d.workspaces,
        ),
        (
            "sheprd_worktrees",
            "Workspaces that are linked Git worktrees, by who keeps them.",
            |d| d.worktrees,
        ),
        ("sheprd_tabs", "Tabs of those workspaces.", |d| d.tabs),
    ];
    for (name, help, counts) in families {
        text.family(name, "gauge", help);
        for (local, location) in [true, false].into_iter().zip(LOCATIONS) {
            for (index, backend) in BACKENDS.iter().enumerate() {
                let count: usize = (tally.devices.iter())
                    .filter(|device| device.local == local)
                    .map(|device| counts(device)[index])
                    .sum();
                text.sample(name, &[("location", location), ("backend", backend)], count);
            }
        }
    }
}

fn agents(text: &mut Text, tally: &Tally) {
    let agents = |local: bool| {
        let devices = tally
            .devices
            .iter()
            .filter(move |device| device.local == local);
        devices.flat_map(|device| &device.agents)
    };
    let name = "sheprd_agents";
    text.family(name, "gauge", "Agents on reachable devices, by state.");
    for (local, location) in [true, false].into_iter().zip(LOCATIONS) {
        for (backend, backend_name) in BACKENDS.iter().enumerate() {
            for (state, state_name) in STATES.iter().enumerate() {
                let count = agents(local).filter(|a| a.backend == backend && a.state == state);
                let labels = [
                    ("location", location),
                    ("backend", *backend_name),
                    ("state", *state_name),
                ];
                text.sample(name, &labels, count.count());
            }
        }
    }
    let name = "sheprd_agents_by_kind";
    text.family(name, "gauge", "The same agents by program, for each seen since the exporter started; generic is any other.");
    for kind in &tally.kinds {
        for (state, state_name) in STATES.iter().enumerate() {
            let all = agents(true).chain(agents(false));
            let count = all.filter(|a| a.kind == *kind && a.state == state).count();
            text.sample(name, &[("agent", kind), ("state", state_name)], count);
        }
    }
    let name = "sheprd_agent_seconds_total";
    text.family(
        name,
        "counter",
        "Time agents spent in each state while this app watched, in seconds.",
    );
    for (state, seconds) in STATES.iter().zip(tally.agent_seconds) {
        text.sample(name, &[("state", state)], seconds);
    }
    let name = "sheprd_agent_state_changes_total";
    text.family(
        name,
        "counter",
        "Times an agent was seen to enter a state from another.",
    );
    for (state, changes) in STATES.iter().zip(tally.agent_changes) {
        text.sample(name, &[("state", state)], changes);
    }
}

fn app(text: &mut Text, tally: &Tally) {
    let app = &tally.app;
    let name = "sheprd_app_tabs";
    text.family(
        name,
        "gauge",
        "Tabs the app itself keeps, by what they show.",
    );
    for (kind, count) in PAGES.iter().zip(app.pages) {
        text.sample(name, &[("kind", kind)], count);
    }
    text.gauge(
        "sheprd_remote_control_running",
        "Whether this computer's remote control service answers.",
        u8::from(app.remote_running),
    );
    text.gauge(
        "sheprd_phones_connected",
        "Paired devices with a stream open to this computer now.",
        app.phones_connected,
    );
    text.known(
        "sheprd_phones_paired",
        "Devices paired with this computer, once Settings or the status bar read them.",
        app.phones_paired,
    );
    text.gauge(
        "sheprd_keep_awake",
        "Whether the app is keeping this computer awake.",
        u8::from(app.keep_awake),
    );
    text.known("sheprd_network_latency_seconds", "Median time to open a connection to the internet, while the status bar shows network quality.", app.latency);
    text.known(
        "sheprd_network_loss_ratio",
        "Share of those connections that failed over five minutes.",
        app.loss,
    );
}

fn plans(text: &mut Text, tally: &Tally) {
    let plans = &tally.plans;
    if plans.windows.is_empty() {
        return;
    }
    let name = "sheprd_plan_usage_ratio";
    text.family(
        name,
        "gauge",
        "Share of an AI plan's window used on this computer's sign-in, as last read.",
    );
    for ((provider, window), plan) in &plans.windows {
        text.sample(
            name,
            &[("provider", provider), ("window", window)],
            plan.used,
        );
    }
    let name = "sheprd_plan_reset_timestamp_seconds";
    text.family(
        name,
        "gauge",
        "When that window starts again, in Unix seconds.",
    );
    for ((provider, window), plan) in &plans.windows {
        if let Some(at) = plan.resets_at {
            text.sample(name, &[("provider", provider), ("window", window)], at);
        }
    }
    text.known(
        "sheprd_plan_updated_timestamp_seconds",
        "When the plans were last read, in Unix seconds.",
        plans.updated,
    );
}

fn host(text: &mut Text, tally: &Tally) {
    let Some(load) = &tally.load else {
        return;
    };
    let share = |percent: f32| f64::from(percent) / 100.;
    text.known(
        "sheprd_host_cpu_usage_ratio",
        "Share of this computer's cores busy.",
        load.cpu.map(share),
    );
    text.known(
        "sheprd_host_cpu_cores",
        "This computer's cores.",
        load.cores,
    );
    text.known(
        "sheprd_host_load1",
        "This computer's one minute load average.",
        load.load.map(|load| load[0]),
    );
    text.known(
        "sheprd_host_memory_used_bytes",
        "This computer's memory in use.",
        load.memory.map(|m| m.used),
    );
    text.known(
        "sheprd_host_memory_total_bytes",
        "This computer's memory.",
        load.memory.map(|m| m.total),
    );
    text.known(
        "sheprd_host_disk_available_bytes",
        "Free space on the disk holding the home folder.",
        load.disk.map(|d| d.available),
    );
    text.known(
        "sheprd_host_disk_total_bytes",
        "Size of the disk holding the home folder.",
        load.disk.map(|d| d.total),
    );
    text.known(
        "sheprd_host_gpu_usage_ratio",
        "Share of the time this computer's GPUs were busy.",
        load.gpu.and_then(|g| g.busy).map(share),
    );
    let video = load.gpu.and_then(|gpu| gpu.memory);
    text.known(
        "sheprd_host_gpu_memory_used_bytes",
        "Video memory in use.",
        video.map(|m| m.used),
    );
    text.known(
        "sheprd_host_gpu_memory_total_bytes",
        "This computer's video memory.",
        video.map(|m| m.total),
    );
}
