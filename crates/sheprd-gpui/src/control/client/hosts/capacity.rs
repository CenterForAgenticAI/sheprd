//! `sheprd capacity`: each host's CPU and memory over a range as two
//! sparklines, with its verdict.

use super::super::{Context, Output, unexpected};
use crate::control::protocol::{
    Request, Response,
    hosts::{
        Capacity, CapacityHost, CapacityMetric, CapacityRange, CapacityReason, CapacityVerdict,
        HostOp, Reply,
    },
};
use std::fmt::Write as _;

pub(in crate::control::client) fn capacity(
    context: &Context,
    range: Option<CapacityRange>,
) -> crate::Result<Output> {
    match context.call(Request::Host, HostOp::Capacity { range })? {
        Response::Host {
            reply: Reply::Capacity(capacity),
        } => {
            let empty = capacity.hosts.is_empty();
            let output = Output::data(text(&capacity), &capacity)?;
            Ok(if empty { output.nothing() } else { output })
        }
        response => Err(unexpected(response)),
    }
}

/// Eighths of a cell, from empty to full; a step with nothing recorded is a
/// dot.
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

pub(super) fn sparkline(values: &[Option<u8>]) -> String {
    values
        .iter()
        .map(|value| match value {
            None => '·',
            Some(value) => BARS[(usize::from(*value) * BARS.len() / 101).min(BARS.len() - 1)],
        })
        .collect()
}

pub(super) fn step(seconds: u64) -> String {
    match seconds / 60 {
        1 => "minute".to_owned(),
        minutes if minutes < 60 => format!("{minutes} minutes"),
        60 => "an hour".to_owned(),
        minutes if minutes < 1440 => format!("{} hours", minutes / 60),
        1440 => "a day".to_owned(),
        minutes => format!("{} days", minutes / 1440),
    }
}

fn metric(metric: CapacityMetric) -> &'static str {
    match metric {
        CapacityMetric::Cpu => "CPU",
        CapacityMetric::Memory => "Memory",
    }
}

fn verdict(host: &CapacityHost) -> String {
    let verdict = match host.verdict {
        CapacityVerdict::Collecting => "Collecting",
        CapacityVerdict::Headroom => "Headroom",
        CapacityVerdict::Tight => "Getting tight",
        CapacityVerdict::Upgrade => "Time to upgrade",
    };
    let reason = match host.reason {
        CapacityReason::Collecting { days } => format!("{days} days recorded so far"),
        CapacityReason::Full {
            metric: m,
            days,
            of,
        } => {
            format!("{} at 90% or more on {days} of {of} days", metric(m))
        }
        CapacityReason::Filling { metric: m, months } => {
            format!("{} full in about {months} months at this pace", metric(m))
        }
        CapacityReason::Steady { metric: m } => format!("{} busy, but not climbing", metric(m)),
        CapacityReason::Room => "plenty of room".to_owned(),
    };
    format!("{verdict}: {reason}")
}

pub(super) fn peak(value: Option<u8>) -> String {
    value.map_or_else(|| "–".to_owned(), |value| format!("{value}%"))
}

pub(in crate::control::client) fn text(capacity: &Capacity) -> String {
    let mut text = format!(
        "Last {}, a step every {}, each its busiest half hour\n",
        capacity.range.name(),
        step(capacity.step_seconds)
    );
    for host in &capacity.hosts {
        let _ = writeln!(text, "\n{}  {}", host.host, verdict(host));
        let _ = writeln!(
            text,
            "  CPU     {:>4}  {}",
            peak(host.cpu_peak),
            sparkline(&host.cpu)
        );
        let _ = writeln!(
            text,
            "  Memory  {:>4}  {}",
            peak(host.memory_peak),
            sparkline(&host.memory)
        );
    }
    if let Some(note) = &capacity.note {
        let _ = write!(text, "\n{note}\n");
    }
    text.trim_end().to_owned()
}
