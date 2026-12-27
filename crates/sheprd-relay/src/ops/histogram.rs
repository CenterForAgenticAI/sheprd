//! A Prometheus histogram kept in atomics: one add to a bucket and one to
//! the sum for each observation, no lock, and a fixed size however much it
//! sees.

use super::metrics::family;
use std::{
    fmt::Write as _,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Duration,
};

/// Upper bounds for how long an operation took, in seconds.
pub const LATENCY: &[f64] = &[
    0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0,
];

/// Microseconds in a second, the unit durations are summed in.
const MICROS: f64 = 1e6;

/// Counts of observations by bucket, and their sum.
#[derive(Debug)]
pub struct Histogram {
    bounds: &'static [f64],
    /// Observations in each bucket alone, the last past every bound; they
    /// are added up when rendered, so an observation touches one.
    buckets: Box<[AtomicU64]>,
    /// How many of the summed units make one of the bounds' units.
    scale: f64,
    sum: AtomicU64,
}

impl Histogram {
    fn new(bounds: &'static [f64], scale: f64) -> Self {
        Self {
            bounds,
            buckets: (0..=bounds.len()).map(|_| AtomicU64::new(0)).collect(),
            scale,
            sum: AtomicU64::new(0),
        }
    }

    /// Durations, against `bounds` in seconds.
    #[must_use]
    pub fn seconds(bounds: &'static [f64]) -> Self {
        Self::new(bounds, MICROS)
    }

    /// Whole amounts, such as bytes, against `bounds` in the same unit.
    #[must_use]
    pub fn amounts(bounds: &'static [f64]) -> Self {
        Self::new(bounds, 1.0)
    }

    fn record(&self, raw: u64) {
        let value = raw as f64 / self.scale;
        let index = self.bounds.partition_point(|bound| *bound < value);
        if let Some(bucket) = self.buckets.get(index) {
            bucket.fetch_add(1, Relaxed);
        }
        self.sum.fetch_add(raw, Relaxed);
    }

    /// Records a duration in a [`Histogram::seconds`].
    pub fn observe(&self, length: Duration) {
        self.record(u64::try_from(length.as_micros()).unwrap_or(u64::MAX));
    }

    /// Records an amount in a [`Histogram::amounts`].
    pub fn add(&self, amount: u64) {
        self.record(amount);
    }

    /// Its series, with `labels` (`key="value"`, or nothing) on each. The
    /// count is the buckets' own total, so the two always agree.
    fn write(&self, out: &mut String, name: &str, labels: &str) {
        let comma = if labels.is_empty() { "" } else { "," };
        let mut count = 0;
        for (bucket, bound) in self.buckets.iter().zip(self.bounds) {
            count += bucket.load(Relaxed);
            let _ = writeln!(
                out,
                "{name}_bucket{{{labels}{comma}le=\"{bound}\"}} {count}"
            );
        }
        count += self.buckets.last().map_or(0, |bucket| bucket.load(Relaxed));
        let _ = writeln!(out, "{name}_bucket{{{labels}{comma}le=\"+Inf\"}} {count}");
        let sum = self.sum.load(Relaxed) as f64 / self.scale;
        let braces = if labels.is_empty() {
            String::new()
        } else {
            format!("{{{labels}}}")
        };
        let _ = writeln!(
            out,
            "{name}_sum{braces} {sum}\n{name}_count{braces} {count}"
        );
    }

    /// The family `name` with this histogram alone.
    pub fn render(&self, out: &mut String, name: &str, help: &str) {
        family(out, name, "histogram", help);
        self.write(out, name, "");
    }
}

/// The family `name` with one of `histograms` for each of `all`, labelled
/// `key`. `histograms` is in the order of `all`.
pub fn histograms<L: Copy>(
    out: &mut String,
    name: &str,
    help: &str,
    key: &str,
    all: &[L],
    label: fn(L) -> &'static str,
    histograms: &[Histogram],
) {
    family(out, name, "histogram", help);
    for (item, histogram) in all.iter().zip(histograms) {
        histogram.write(out, name, &format!("{key}=\"{}\"", label(*item)));
    }
}
