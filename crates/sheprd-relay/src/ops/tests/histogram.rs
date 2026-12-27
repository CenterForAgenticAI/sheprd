//! Histograms: cumulative buckets that agree with their count.

use crate::ops::histogram::{Histogram, histograms};
use std::time::Duration;

#[test]
fn buckets_are_cumulative_and_hold_their_bound() {
    let lengths = Histogram::seconds(&[0.1, 1.0, 10.0]);
    // On a bound counts in it, past the last only in `+Inf`.
    for millis in [50, 100, 101, 10_000, 60_000] {
        lengths.observe(Duration::from_millis(millis));
    }
    let mut out = String::new();
    lengths.render(&mut out, "wait_seconds", "Waits.");
    assert_eq!(
        out,
        "# HELP wait_seconds Waits.\n# TYPE wait_seconds histogram\n\
         wait_seconds_bucket{le=\"0.1\"} 2\n\
         wait_seconds_bucket{le=\"1\"} 3\n\
         wait_seconds_bucket{le=\"10\"} 4\n\
         wait_seconds_bucket{le=\"+Inf\"} 5\n\
         wait_seconds_sum 70.251\nwait_seconds_count 5\n"
    );
}

#[test]
fn each_label_has_its_own_series() {
    let sides = [
        Histogram::amounts(&[1_024.0]),
        Histogram::amounts(&[1_024.0]),
    ];
    sides[0].add(2_000);
    let mut out = String::new();
    let name = |up: bool| if up { "up" } else { "down" };
    histograms(
        &mut out,
        "size_bytes",
        "Sizes.",
        "direction",
        &[true, false],
        name,
        &sides,
    );
    for line in [
        "size_bytes_bucket{direction=\"up\",le=\"1024\"} 0",
        "size_bytes_bucket{direction=\"up\",le=\"+Inf\"} 1",
        "size_bytes_sum{direction=\"up\"} 2000",
        "size_bytes_count{direction=\"down\"} 0",
    ] {
        assert!(out.lines().any(|found| found == line), "missing {line}");
    }
}
