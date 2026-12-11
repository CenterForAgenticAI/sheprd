//! What the history means: values per step of a range, and whether a host
//! has room, is getting tight, or needs replacing.

use super::track::{KEEP, SLOTS_PER_DAY, Track};
use crate::control::protocol::hosts::{
    CapacityMetric as Metric, CapacityReason as Reason, CapacityVerdict as Verdict,
};
use serde::{Deserialize, Serialize};

/// Which page the Usage section shows: agents' estimated cost or tokens,
/// their plan limits, machines' CPU and memory, or the person's own use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Page {
    #[default]
    Cost,
    Tokens,
    Plans,
    Machines,
    /// The person's own use: prompts, hours, streaks, clicks.
    You,
}

/// How the Machines page draws the hosts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Layout {
    #[default]
    Table,
    Lines,
    Heatmap,
}

impl Layout {
    pub(crate) const ALL: [Self; 3] = [Self::Table, Self::Lines, Self::Heatmap];
}

/// A host's CPU and memory per step, oldest first, ending with the step
/// that holds `now`. A step's value is its busiest slot; None when nothing
/// was recorded in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Series {
    pub cpu: Vec<Option<u8>>,
    pub memory: Vec<Option<u8>>,
}

impl Series {
    pub(crate) fn of(track: &Track, now: u64, step: u64, steps: u64) -> Self {
        let mut series = Self::default();
        let first = (now + 1).saturating_sub(step * steps);
        for index in 0..steps {
            let from = first + index * step;
            let (mut cpu, mut memory) = (None::<u8>, None::<u8>);
            for slot in from..from + step {
                let (c, m) = track.at(slot);
                cpu = cpu.max(c);
                memory = memory.max(m);
            }
            series.cpu.push(cpu);
            series.memory.push(memory);
        }
        series
    }
}

/// The level a range's steps stayed under but for their busiest 5%.
pub(crate) fn busy(values: &[Option<u8>]) -> Option<u8> {
    let mut seen: Vec<u8> = values.iter().flatten().copied().collect();
    seen.sort_unstable();
    let index = (seen.len() * 95 / 100).min(seen.len().checked_sub(1)?);
    seen.get(index).copied()
}

/// Levels, in percent, where a step turns yellow and red.
pub(crate) const TIGHT: u8 = 65;
pub(crate) const FULL: u8 = 85;

/// A day counts as full at this level.
pub(crate) const FULL_DAY: u8 = 90;
/// The recent days' average that calls for an upgrade.
const UPGRADE_MEMORY: f32 = 85.;
const UPGRADE_CPU: f32 = 80.;
/// Days recorded before a verdict is given.
const LEAST_DAYS: usize = 3;
/// Days recorded before a trend is projected.
const TREND_DAYS: usize = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Judgement {
    pub verdict: Verdict,
    pub reason: Reason,
}

/// Judged on daily peaks: the last 14 days for the level, the last 30 for
/// how often it was full, and all 90 for the trend.
pub(crate) fn judge(track: &Track, now: u64) -> Judgement {
    let days = Series::of(track, now, SLOTS_PER_DAY, KEEP / SLOTS_PER_DAY);
    let recorded = days
        .cpu
        .iter()
        .zip(&days.memory)
        .filter(|(c, m)| c.is_some() || m.is_some())
        .count();
    let recent = |values: &[Option<u8>]| mean(&values[values.len().saturating_sub(14)..]);
    let (cpu, memory) = (recent(&days.cpu), recent(&days.memory));
    let from = days.cpu.len().saturating_sub(14);
    let seen_recently = days.cpu[from..]
        .iter()
        .zip(&days.memory[from..])
        .filter(|(c, m)| c.is_some() || m.is_some())
        .count();
    if seen_recently < LEAST_DAYS {
        return Judgement {
            verdict: Verdict::Collecting,
            reason: Reason::Collecting {
                days: count(recorded),
            },
        };
    }
    let (cpu, memory) = (cpu.unwrap_or(0.), memory.unwrap_or(0.));
    let month = |values: &[Option<u8>]| values[values.len().saturating_sub(30)..].to_vec();
    let full = |metric: Metric, values: &[Option<u8>]| {
        let month = month(values);
        Reason::Full {
            metric,
            days: count(month.iter().flatten().filter(|v| **v >= FULL_DAY).count()),
            of: count(month.iter().flatten().count()),
        }
    };
    if memory >= UPGRADE_MEMORY {
        return Judgement {
            verdict: Verdict::Upgrade,
            reason: full(Metric::Memory, &days.memory),
        };
    }
    if cpu >= UPGRADE_CPU {
        return Judgement {
            verdict: Verdict::Upgrade,
            reason: full(Metric::Cpu, &days.cpu),
        };
    }
    let (tight, level) = (f32::from(TIGHT), |metric| match metric {
        Metric::Cpu => cpu,
        Metric::Memory => memory,
    });
    if memory < tight && cpu < tight {
        return Judgement {
            verdict: Verdict::Headroom,
            reason: Reason::Room,
        };
    }
    let metric = if memory >= cpu {
        Metric::Memory
    } else {
        Metric::Cpu
    };
    let values = match metric {
        Metric::Cpu => &days.cpu,
        Metric::Memory => &days.memory,
    };
    let reason = match monthly_rise(values) {
        Some(rise) if rise >= 1. => Reason::Filling {
            metric,
            months: ((95. - level(metric)) / rise).clamp(1., 99.).round() as u32,
        },
        _ => Reason::Steady { metric },
    };
    Judgement {
        verdict: Verdict::Tight,
        reason,
    }
}

fn mean(values: &[Option<u8>]) -> Option<f32> {
    let seen: Vec<f32> = values.iter().flatten().map(|v| f32::from(*v)).collect();
    (!seen.is_empty()).then(|| seen.iter().sum::<f32>() / seen.len() as f32)
}

/// Percentage points gained per 30 days, by least squares over the days
/// recorded; None with fewer than [`TREND_DAYS`].
fn monthly_rise(values: &[Option<u8>]) -> Option<f32> {
    let points: Vec<(f32, f32)> = values
        .iter()
        .enumerate()
        .filter_map(|(day, value)| Some((day as f32, f32::from((*value)?))))
        .collect();
    if points.len() < TREND_DAYS {
        return None;
    }
    let n = points.len() as f32;
    let (sx, sy) = points.iter().fold((0., 0.), |(x, y), p| (x + p.0, y + p.1));
    let (mx, my) = (sx / n, sy / n);
    let (num, den) = points.iter().fold((0., 0.), |(num, den), (x, y)| {
        (num + (x - mx) * (y - my), den + (x - mx) * (x - mx))
    });
    (den > 0.).then(|| num / den * 30.)
}

fn count(days: usize) -> u32 {
    u32::try_from(days).unwrap_or(u32::MAX)
}
