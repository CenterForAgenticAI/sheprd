//! `sheprd metrics`: the fleet's agents over a range as sparklines, then
//! each host's agents and load.

use super::{
    super::{Context, Output, unexpected},
    capacity::{peak, sparkline, step},
};
use crate::control::protocol::{
    Request, Response,
    hosts::{AgentHistory, FleetMetrics, HostMetrics, HostOp, MetricsFault, MetricsRange, Reply},
};
use std::fmt::Write as _;

pub(in crate::control::client) fn metrics(
    context: &Context,
    range: Option<MetricsRange>,
) -> crate::Result<Output> {
    match context.call(Request::Host, HostOp::Metrics { range })? {
        Response::Host {
            reply: Reply::Metrics(metrics),
        } => {
            let output = Output::data(text(&metrics), &metrics)?;
            Ok(if metrics.machines == 0 {
                output.nothing()
            } else {
                output
            })
        }
        response => Err(unexpected(response)),
    }
}

fn spent(seconds: u64) -> String {
    match seconds / 60 {
        minutes if minutes < 60 => format!("{minutes} min"),
        _ => format!("{:.1} h", seconds as f64 / 3600.),
    }
}

/// Counts as percents of `peak`, for a sparkline.
fn scaled(values: &[Option<u32>], peak: u32) -> Vec<Option<u8>> {
    let part = |value: u32| u64::from(value) * 100 / u64::from(peak.max(1));
    values
        .iter()
        .map(|value| value.map(|value| u8::try_from(part(value)).unwrap_or(100)))
        .collect()
}

fn agents(text: &mut String, agents: &AgentHistory) {
    for (name, seconds, values) in [
        ("Working", agents.working_seconds, &agents.working),
        ("Waiting", agents.waiting_seconds, &agents.waiting),
    ] {
        let line = sparkline(&scaled(values, agents.peak()));
        let _ = writeln!(text, "  {name}  {:>8}  {line}", spent(seconds));
    }
}

fn host(text: &mut String, host: &HostMetrics) {
    let mut about = Vec::new();
    if !host.online {
        about.push("offline".to_owned());
    }
    if let Some(same) = &host.same_as {
        about.push(format!("the same machine as {same}, counted once"));
    }
    match (host.fault, &host.agents) {
        (Some(MetricsFault::Outdated), _) => about
            .push("no history: install or update Sheprd's remote control service there".to_owned()),
        (Some(MetricsFault::Unrecorded), _) => {
            about.push("no history: turn on or restart remote control there".to_owned());
        }
        (Some(MetricsFault::Unidentified), _) => about
            .push("no history: a socket path does not tell which computer it leads to".to_owned()),
        (Some(MetricsFault::Failed), None) => about.push("could not be read".to_owned()),
        (Some(MetricsFault::Failed), Some(_)) => {
            about.push("could not be read again; this is its last answer".to_owned());
        }
        (None, None) if host.online => about.push("did not answer in time".to_owned()),
        (None, _) => {}
    }
    let about = about.join("; ");
    let gap = if about.is_empty() { "" } else { "  " };
    let _ = writeln!(text, "\n{}{gap}{about}", host.host);
    // Its history is under the other name.
    if host.same_as.is_some() {
        return;
    }
    let Some(own) = &host.agents else { return };
    agents(text, own);
    for (name, values) in [("CPU    ", &host.cpu), ("Memory ", &host.memory)] {
        let most = values.iter().flatten().copied().max();
        let _ = writeln!(text, "  {name}  {:>8}  {}", peak(most), sparkline(values));
    }
}

pub(in crate::control::client) fn text(metrics: &FleetMetrics) -> String {
    let mut text = format!(
        "Last {}, a step every {}, each its busiest moment\n",
        metrics.range.name(),
        step(metrics.step_seconds)
    );
    if metrics.machines > 0 {
        let peak = metrics.total.peak();
        // Machines may peak at different times within a step.
        let _ = match metrics.machines {
            1 => writeln!(
                text,
                "\nEvery machine  1 machine, up to {peak} agents at once"
            ),
            many => writeln!(
                text,
                "\nEvery machine  {many} machines, their peaks adding up to {peak} agents"
            ),
        };
        agents(&mut text, &metrics.total);
    }
    for one in &metrics.hosts {
        host(&mut text, one);
    }
    text.trim_end().to_owned()
}
