use super::*;
use std::time::Duration;

const DAY: u32 = 24 * 60;

#[test]
fn each_range_fits_in_the_most_steps() {
    assert_eq!(Range::Day.step(), 30);
    assert_eq!(Range::Week.step(), 240);
    assert_eq!(Range::Month.step(), 1440);
    assert_eq!(Range::Quarter.step(), 2880);
    for range in [Range::Day, Range::Week, Range::Month, Range::Quarter] {
        assert!(range.minutes().div_ceil(range.step()) <= MOST);
        assert_eq!(range.step() % BUCKET, 0);
    }
}

#[test]
fn a_bucket_keeps_its_95th_percentile_not_a_short_spike() {
    let mut spread = Spread::default();
    assert_eq!(spread.busy(), None);
    for _ in 0..95 {
        spread.add(20);
    }
    for _ in 0..5 {
        spread.add(100);
    }
    assert_eq!(spread.busy(), Some(20));
    spread.add(100);
    assert_eq!(spread.busy(), Some(100));
    let mut one = Spread::default();
    one.add(130);
    assert_eq!(one.busy(), Some(100));
}

#[test]
fn a_bucket_closes_when_a_sample_lands_in_the_next() {
    let mut history = History::default();
    assert!(!history.record(0, 10, 50));
    assert!(!history.record(29, 30, 60));
    assert!(history.record(30, 5, 5));
    assert_eq!(history.buckets, [Bucket(0, 30, 60)]);
}

#[test]
fn a_step_shows_its_busiest_bucket_and_gaps_stay_empty() {
    let mut history = History::default();
    // Two buckets in a 4 hour step, none in the next, then the open bucket
    // in the step holding now.
    let base = 10 * DAY;
    history.record(base, 10, 40);
    history.record(base + 30, 70, 20);
    history.record(base + 9 * 60, 15, 30);
    let view = history.view(Range::Week, base + 9 * 60);
    assert_eq!(view.step_minutes, 240);
    assert_eq!(view.cpu.len(), 42);
    assert_eq!(view.end_ms, u64::from(base + 12 * 60) * 60_000);
    assert!(view.cpu[..39].iter().all(Option::is_none));
    let tail = |values: &[Option<u8>]| values[39..].to_vec();
    assert_eq!(tail(&view.cpu), [Some(70), None, Some(15)]);
    assert_eq!(tail(&view.memory), [Some(40), None, Some(30)]);
}

#[test]
fn buckets_older_than_90_days_go() {
    let mut history = History::default();
    history.record(0, 1, 1);
    history.record(BUCKET, 2, 2);
    history.record(90 * DAY, 3, 3);
    history.record(90 * DAY + BUCKET, 4, 4);
    // The first bucket fell out once one 90 days later closed.
    assert_eq!(
        history.buckets,
        [Bucket(1, 2, 2), Bucket(90 * DAY / BUCKET, 3, 3)]
    );
}

#[test]
fn a_clock_set_back_does_not_reorder_the_history() {
    let mut history = History::default();
    history.record(600, 10, 10);
    history.record(630, 20, 20);
    history.record(300, 90, 90);
    assert!(!history.record(330, 1, 1));
    assert_eq!(history.buckets, [Bucket(20, 10, 10), Bucket(21, 20, 20)]);
}

#[test]
fn the_history_survives_a_restart_without_its_open_bucket() {
    let dir = tempfile::tempdir().unwrap();
    let start = UNIX_EPOCH + Duration::from_secs(1_770_000_000);
    let store = Store::open(dir.path());
    store.record(start, 30, 60);
    store.record(start + Duration::from_secs(30 * 60), 50, 80);
    let reopened = Store::open(dir.path());
    let view = reopened.view(Range::Day, start + Duration::from_secs(30 * 60));
    assert_eq!(view.cpu.iter().flatten().collect::<Vec<_>>(), [&30]);
    assert_eq!(view.memory.iter().flatten().collect::<Vec<_>>(), [&60]);
}

#[test]
fn an_unreadable_file_starts_an_empty_history() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), b"not json").unwrap();
    let view = Store::open(dir.path()).view(Range::Day, SystemTime::now());
    assert!(view.cpu.iter().all(Option::is_none));
}
