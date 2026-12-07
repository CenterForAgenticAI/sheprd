#![allow(clippy::unwrap_used)]

use super::*;
use std::time::Duration;
use track::{KEEP, SLOTS_PER_DAY};

const NOW: u64 = 1_000_000;

/// A track with one sample per day, the last on `NOW`'s slot.
fn daily(values: &[(f32, f32)]) -> Track {
    let mut track = Track::default();
    let first = NOW - (values.len() as u64 - 1) * SLOTS_PER_DAY;
    for (day, (cpu, memory)) in values.iter().enumerate() {
        track.record(
            first + day as u64 * SLOTS_PER_DAY,
            Some(*cpu),
            Some(*memory),
        );
    }
    track
}

#[test]
fn a_slot_keeps_its_95th_percentile_so_a_brief_spike_does_not_count() {
    let mut track = Track::default();
    for _ in 0..100 {
        track.record(NOW, Some(10.), Some(40.));
    }
    for _ in 0..5 {
        track.record(NOW, Some(100.), Some(40.));
    }
    assert_eq!(track.at(NOW), (Some(10), Some(40)));
    // A tenth of the slot at full load is no spike.
    for _ in 0..10 {
        track.record(NOW, Some(100.), Some(40.));
    }
    assert_eq!(track.at(NOW), (Some(100), Some(40)));
}

#[test]
fn closing_slots_leaves_unsampled_ones_empty() {
    let mut track = Track::default();
    assert!(!track.record(NOW, Some(20.), Some(30.)));
    assert!(track.record(NOW + 3, Some(50.), None));
    assert_eq!(track.at(NOW), (Some(20), Some(30)));
    assert_eq!(track.at(NOW + 1), (None, None));
    assert_eq!(track.at(NOW + 2), (None, None));
    // The open slot reads as far as it has got.
    assert_eq!(track.at(NOW + 3), (Some(50), None));
    assert_eq!(track.newest(), Some(NOW + 3));
}

#[test]
fn a_sample_from_before_the_open_slot_is_dropped() {
    let mut track = Track::default();
    track.record(NOW, Some(20.), Some(30.));
    assert!(!track.record(NOW - 1, Some(99.), Some(99.)));
    assert_eq!(track.at(NOW - 1), (None, None));
    assert_eq!(track.at(NOW), (Some(20), Some(30)));
}

#[test]
fn only_ninety_days_are_kept() {
    let mut track = Track::default();
    for slot in 0..KEEP + 10 {
        track.record(NOW + slot, Some(1.), Some(1.));
    }
    track.record(NOW + KEEP + 10, Some(1.), Some(1.));
    // Ten slots too many: the oldest ten went.
    assert_eq!(track.at(NOW + 9), (None, None));
    assert_eq!(track.at(NOW + 10), (Some(1), Some(1)));
    assert!(track.valid());
    // A gap longer than the history starts it over.
    track.record(NOW + 3 * KEEP, Some(5.), Some(5.));
    track.record(NOW + 3 * KEEP + 1, Some(5.), Some(5.));
    assert_eq!(track.at(NOW + KEEP + 5), (None, None));
    assert_eq!(track.at(NOW + 3 * KEEP), (Some(5), Some(5)));
}

#[test]
fn each_range_shows_at_most_48_steps_of_a_growing_size() {
    let steps: Vec<(u64, u64)> = Range::ALL
        .iter()
        .map(|range| (range.step(), range.steps()))
        .collect();
    // 30 min, 4 hours, 1 day, 2 days.
    assert_eq!(steps, [(1, 48), (8, 42), (48, 30), (96, 45)]);
    assert!(Range::ALL.iter().all(|range| range.steps() <= 48));
    assert_eq!(Range::Week.step_seconds(), 4 * 3600);
}

#[test]
fn a_step_shows_its_busiest_slot_and_ends_on_now() {
    let mut track = Track::default();
    track.record(NOW - 9, Some(30.), Some(10.));
    track.record(NOW - 8, Some(70.), Some(20.));
    track.record(NOW, Some(5.), Some(60.));
    let series = Series::of(&track, NOW, 8, 3);
    assert_eq!(series.cpu, [None, Some(70), Some(5)]);
    assert_eq!(series.memory, [None, Some(20), Some(60)]);
    assert_eq!(busy(&series.cpu), Some(70));
    assert_eq!(busy(&[None, None]), None);
}

#[test]
fn a_host_is_not_judged_before_three_days_are_recorded() {
    let judgement = judge(&daily(&[(95., 95.), (95., 95.)]), NOW);
    assert_eq!(judgement.verdict, Verdict::Collecting);
    assert_eq!(judgement.reason, Reason::Collecting { days: 2 });
}

#[test]
fn memory_full_most_days_calls_for_an_upgrade() {
    let days: Vec<(f32, f32)> = (0..20)
        .map(|day| (40., if day % 4 == 0 { 84. } else { 92. }))
        .collect();
    let judgement = judge(&daily(&days), NOW);
    assert_eq!(judgement.verdict, Verdict::Upgrade);
    assert_eq!(
        judgement.reason,
        Reason::Full {
            metric: Metric::Memory,
            days: 15,
            of: 20,
        }
    );
}

#[test]
fn a_climbing_host_is_tight_and_projected_to_fill() {
    // From 55% to 74% over 60 days: about 10 points a month.
    let days: Vec<(f32, f32)> = (0..60).map(|day| (30., 55. + day as f32 / 3.)).collect();
    let judgement = judge(&daily(&days), NOW);
    assert_eq!(judgement.verdict, Verdict::Tight);
    let Reason::Filling { metric, months } = judgement.reason else {
        panic!("{judgement:?}");
    };
    assert_eq!(metric, Metric::Memory);
    assert!((2..=3).contains(&months), "{months}");
    // Level but busy.
    let flat: Vec<(f32, f32)> = (0..30).map(|_| (70., 40.)).collect();
    assert_eq!(
        judge(&daily(&flat), NOW).reason,
        Reason::Steady {
            metric: Metric::Cpu
        }
    );
}

#[test]
fn a_host_reporting_only_memory_is_still_judged() {
    let mut track = Track::default();
    for day in 0..10u64 {
        track.record(NOW - (9 - day) * SLOTS_PER_DAY, None, Some(95.));
    }
    let judgement = judge(&track, NOW);
    assert_eq!(judgement.verdict, Verdict::Upgrade);
    assert_eq!(
        judgement.reason,
        Reason::Full {
            metric: Metric::Memory,
            days: 10,
            of: 10,
        }
    );
}

#[test]
fn a_quiet_host_has_headroom() {
    let days: Vec<(f32, f32)> = (0..10).map(|_| (20., 30.)).collect();
    let judgement = judge(&daily(&days), NOW);
    assert_eq!(judgement.verdict, Verdict::Headroom);
    assert_eq!(judgement.reason, Reason::Room);
}

#[test]
fn the_saved_file_round_trips_and_a_damaged_track_is_dropped() {
    let mut saved = Saved::default();
    saved.view.layout = Layout::Heatmap;
    saved.view.range = Range::Quarter;
    saved
        .hosts
        .insert("local".into(), daily(&[(10., 20.), (30., 40.)]));
    let text = serde_json::to_string(&saved).unwrap();
    let read: Saved = serde_json::from_str(&text).unwrap();
    assert_eq!(read.view, saved.view);
    assert_eq!(read.hosts["local"], saved.hosts["local"]);
    assert!(text.contains(r#""layout":"heatmap""#), "{text}");

    let damaged = r#"{"start":5,"cpu":[1,2],"memory":[1]}"#;
    assert!(!serde_json::from_str::<Track>(damaged).unwrap().valid());
    let over = r#"{"start":5,"cpu":[101],"memory":[1]}"#;
    assert!(!serde_json::from_str::<Track>(over).unwrap().valid());
}

#[test]
fn hosts_are_keyed_by_how_they_are_reached() {
    assert_eq!(key(&Host::Local), "local");
    assert_eq!(
        key(&Host::Ssh("m4-pro-1.local".into())),
        "ssh:m4-pro-1.local"
    );
    assert_eq!(key(&Host::Wsl("Ubuntu".into())), "wsl:Ubuntu");
    assert_eq!(key(&Host::Demo), "demo");
}

#[test]
fn recording_keeps_memory_as_a_share_of_the_total() {
    let mut capacity = Capacity::default();
    let now = UNIX_EPOCH + Duration::from_secs(NOW * SLOT_SECONDS);
    capacity.record("local", Some(12.), Some(75.), now);
    let track = capacity.track("local").unwrap();
    assert_eq!(track.at(NOW), (Some(12), Some(75)));
    // Closing a slot marks it for saving, at most every few minutes.
    capacity.record(
        "local",
        Some(12.),
        Some(75.),
        now + Duration::from_secs(SLOT_SECONDS),
    );
    assert!(!capacity.dirty);
    assert_eq!(capacity.saved_at, (NOW + 1) * SLOT_SECONDS);
    capacity.record("other", Some(1.), Some(1.), now);
    capacity.record(
        "other",
        Some(1.),
        Some(1.),
        now + Duration::from_secs(SLOT_SECONDS + 60),
    );
    assert!(capacity.dirty);
}
