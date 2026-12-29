use super::*;
use std::time::UNIX_EPOCH;

/// Midnight UTC, so every range's steps start on it.
const START: u32 = 20_000 * 24 * 60;

fn at(minute: u32, second: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(u64::from(minute) * 60 + second)
}

fn sample(cpu: u8, working: u16, waiting: u16) -> Sample {
    Sample {
        load: Some((cpu, 50)),
        working,
        waiting,
    }
}

/// Samples every five seconds over the minutes `from..to`.
fn run(recorder: &mut Recorder, from: u32, to: u32, reading: Sample) {
    for minute in from..to {
        for second in (0..60).step_by(5) {
            recorder.record(at(minute, second), reading);
        }
    }
}

fn spent(steps: &[Option<u32>]) -> u32 {
    steps.iter().flatten().sum()
}

#[test]
fn time_between_samples_is_not_rounded_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    // 5.01 seconds apart for just over half an hour.
    for index in 0..=360u32 {
        let now = at(START, 0) + Duration::from_millis(5_010) * index;
        recorder.record(now, sample(10, 1, 2));
    }
    recorder.record(at(START + 31, 0), sample(10, 0, 0));
    let view = recorder.history.view(MetricsRange::Hour, at(START + 31, 0));
    let real = 5_010 * 360 / 1000;
    assert!(spent(&view.working_seconds).abs_diff(real) <= 1);
    assert!(spent(&view.waiting_seconds).abs_diff(2 * real) <= 2);
}

#[test]
fn an_hour_shows_each_minutes_agents_and_load() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    run(&mut recorder, START, START + 2, sample(10, 2, 0));
    run(&mut recorder, START + 2, START + 4, sample(70, 1, 3));
    recorder.record(at(START + 4, 0), sample(0, 0, 0));

    let view = History::read(dir.path()).view(MetricsRange::Hour, at(START + 4, 0));
    assert_eq!(view.working.len(), 60);
    assert_eq!(view.last_step, START + 4);
    // The last minute is still open, so not in the files.
    assert_eq!(
        view.working[54..],
        [None, Some(2), Some(2), Some(1), Some(1), None]
    );
    assert_eq!(view.waiting[55..59], [Some(0), Some(0), Some(3), Some(3)]);
    assert_eq!(view.cpu[55..59], [Some(10), Some(10), Some(70), Some(70)]);
    // The first sample has nothing before it to count from.
    assert_eq!(spent(&view.working_seconds), 2 * 115 + 120);
    assert_eq!(spent(&view.waiting_seconds), 3 * 120);
}

#[test]
fn a_sleeping_computer_leaves_a_gap_and_counts_no_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    run(&mut recorder, START, START + 1, sample(10, 1, 0));
    run(&mut recorder, START + 40, START + 41, sample(10, 1, 0));
    recorder.record(at(START + 41, 0), sample(10, 1, 0));
    let view = recorder.history.view(MetricsRange::Hour, at(START + 41, 0));
    assert_eq!(view.working.iter().flatten().count(), 2);
    assert_eq!(spent(&view.working_seconds), 2 * 55);
}

#[test]
fn long_ranges_read_half_hours_and_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    let machine = recorder.history.machine.clone();
    assert_eq!(machine.len(), 32);
    run(&mut recorder, START, START + 45, sample(20, 4, 1));
    drop(recorder);

    let mut recorder = Recorder::open(dir.path());
    assert_eq!(recorder.history.machine, machine);
    assert_eq!(recorder.history.halves.len(), 1, "one finished half hour");
    run(&mut recorder, START + 50, START + 61, sample(20, 6, 0));
    assert_eq!(recorder.history.halves.len(), 2);
    // Closes the last minute, which is what puts it in the files.
    recorder.record(at(START + 61, 0), sample(20, 6, 0));

    let read = History::read(dir.path());
    let day = read.view(MetricsRange::Day, at(START + 61, 0));
    assert_eq!(day.working[45..], [Some(4), Some(6), Some(6)]);
    assert_eq!(day.waiting[45..], [Some(1), Some(1), Some(0)]);
    let week = read.view(MetricsRange::Week, at(START + 61, 0));
    assert_eq!(week.working.len(), 42);
    assert_eq!(week.working[40..], [None, Some(6)]);
    assert_eq!(spent(&week.working_seconds), spent(&day.working_seconds));
}

#[test]
fn a_damaged_line_loses_that_minute_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    run(&mut recorder, START, START + 3, sample(10, 1, 0));
    let path = dir.path().join(MINUTES_FILE);
    let mut text = std::fs::read_to_string(&path).unwrap();
    let after = text.find('\n').unwrap() + 1;
    text.insert_str(after, "{\"m\":12\n");
    let mut bytes = text.into_bytes();
    bytes.splice(after..after, *b"\xff\xfe\n");
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(History::read(dir.path()).minutes.len(), 2);
}

#[test]
fn the_minutes_file_stays_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    let most = u32::try_from(MOST_LINES).unwrap();
    for minute in 0..most * 2 {
        recorder.record(at(START + minute, 0), sample(10, 1, 0));
    }
    let lines = std::fs::read_to_string(dir.path().join(MINUTES_FILE))
        .unwrap()
        .lines()
        .count();
    assert!(lines <= MOST_LINES, "{lines}");
    assert_eq!(recorder.history.minutes.len(), KEPT_MINUTES);
}

#[test]
fn a_clock_set_back_does_not_reorder_the_minutes() {
    let mut history = History::default();
    let minute = |at| Minute {
        at,
        cpu: None,
        memory: None,
        agents: Agents::default(),
    };
    assert!(history.push(minute(10)));
    assert!(!history.push(minute(9)));
    assert!(!history.push(minute(10)));
    assert!(history.push(minute(11)));
}

#[test]
fn older_load_peaks_fill_what_the_minutes_do_not_reach() {
    let dir = tempfile::tempdir().unwrap();
    let store = super::super::history::Store::open(dir.path());
    store.record(at(START, 0), 80, 60);
    store.record(at(START + 30, 0), 5, 5);
    let now = at(START + 30, 0);
    let mut metrics = History::default().view(MetricsRange::Day, now);
    store.fill(MetricsRange::Day, now, std::iter::empty(), &mut metrics);
    assert_eq!(metrics.cpu[46], Some(80));
    assert_eq!(metrics.memory[46], Some(60));
}

#[test]
fn a_long_step_holds_the_half_hours_its_load_history_lacks() {
    use super::super::history::Store;
    let dir = tempfile::tempdir().unwrap();
    // A week's steps hold eight half hours.
    let start = START.next_multiple_of(240);
    let mut recorder = Recorder::open(dir.path());
    let week = |history: &History, now| {
        let mut metrics = history.view(MetricsRange::Week, now);
        // Read from its file, as the operation does: only closed buckets.
        let store = Store::open(dir.path());
        store.fill(MetricsRange::Week, now, history.loads(), &mut metrics);
        (
            *metrics.cpu.last().unwrap(),
            *metrics.memory.last().unwrap(),
        )
    };
    let store = Store::open(dir.path());
    for minute in start..start + 45 {
        let cpu = if minute < start + 30 { 10 } else { 90 };
        store.record(at(minute, 0), cpu, 50);
        run(&mut recorder, minute, minute + 1, sample(cpu, 0, 0));
    }
    let now = at(start + 45, 0);
    assert_eq!(week(&recorder.history, now), (Some(90), Some(50)));
    assert_eq!(week(&History::default(), now), (Some(10), Some(50)));

    // The service starts again, which loses the half hour that was open.
    let store = Store::open(dir.path());
    for minute in start + 60..start + 95 {
        store.record(at(minute, 0), 10, 50);
        run(&mut recorder, minute, minute + 1, sample(10, 0, 0));
    }
    let now = at(start + 95, 0);
    assert_eq!(week(&recorder.history, now), (Some(90), Some(50)));
}

#[test]
fn a_spike_reads_the_same_before_and_after_its_minutes_are_gone() {
    let dir = tempfile::tempdir().unwrap();
    let store = super::super::history::Store::open(dir.path());
    let mut recorder = Recorder::open(dir.path());
    for index in 0..=360u32 {
        let now = at(START, 0) + Duration::from_secs(5) * index;
        let cpu = if index == 100 { 100 } else { 10 };
        store.record(now, cpu, 50);
        recorder.record(now, sample(cpu, 0, 0));
    }
    let now = at(START + 30, 0);
    let read = |history: &History, range| {
        let mut metrics = history.view(range, now);
        store.fill(range, now, history.loads(), &mut metrics);
        metrics.cpu
    };
    let (kept, gone) = (&recorder.history, History::default());
    assert_eq!(read(kept, MetricsRange::Day)[46], Some(10));
    assert_eq!(read(&gone, MetricsRange::Day)[46], Some(10));
    // A minute's own peak still shows.
    assert!(read(kept, MetricsRange::Hour).contains(&Some(100)));
}

#[test]
fn a_clock_briefly_ahead_does_not_stop_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    run(&mut recorder, START, START + 5, sample(10, 1, 0));
    let ahead = START + 40 * 24 * 60;
    run(&mut recorder, ahead, ahead + 35, sample(10, 9, 0));
    run(&mut recorder, START + 45, START + 50, sample(10, 2, 0));
    drop(recorder);
    let read = History::read(dir.path());
    assert!(read.minutes.iter().all(|minute| minute.at < ahead));
    assert!(read.halves.iter().all(|half| half.at < ahead / HALF));
    assert_eq!(read.minutes.back().unwrap().agents.working, 2);
    assert_eq!(read.minutes.front().unwrap().at, START);
}

#[test]
fn a_half_hour_cut_short_by_a_clock_ahead_counts_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    let start = START / HALF * HALF;
    run(&mut recorder, start, start + 5, sample(10, 1, 0));
    let ahead = start + 40 * 24 * 60;
    run(&mut recorder, ahead, ahead + 10, sample(10, 9, 0));
    run(&mut recorder, start + 10, start + 35, sample(10, 1, 0));
    drop(recorder);
    let read = History::read(dir.path());
    let kept: Vec<_> = read.halves.iter().map(|half| half.at).collect();
    assert_eq!(kept, [start / HALF]);
    let half = read.halves[0].agents;
    let minutes = read.minutes.iter().filter(|m| m.at < start + HALF);
    let seconds: u32 = minutes.map(|m| m.agents.working_seconds).sum();
    assert_eq!((half.working, half.working_seconds), (1, seconds));
    assert!(seconds > 20 * 60, "{seconds}");
}

#[test]
fn a_clock_not_yet_set_keeps_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    run(&mut recorder, START, START + 10, sample(10, 1, 0));
    run(&mut recorder, 5, 10, sample(10, 1, 0));
    // The tenth was open, and closes when the clock changes.
    let kept: Vec<_> = recorder.history.minutes.iter().map(|m| m.at).collect();
    assert_eq!(kept, (START..START + 10).collect::<Vec<_>>());
}

#[test]
fn deleting_the_minutes_file_does_not_stop_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::open(dir.path());
    run(&mut recorder, START, START + 3, sample(10, 1, 0));
    std::fs::remove_file(dir.path().join(MINUTES_FILE)).unwrap();
    run(&mut recorder, START + 3, START + 5, sample(10, 1, 0));
    assert_eq!(History::read(dir.path()).minutes.len(), 4);
}

#[test]
fn a_service_given_another_directory_is_found_from_the_default() {
    let root = tempfile::tempdir().unwrap();
    let (default, other) = (root.path().join("app/remote"), root.path().join("remote"));
    std::fs::create_dir(&other).unwrap();
    assert_eq!(recorded_in(&default), default);

    announce(&other, &default).unwrap();
    // Announced, but nothing recorded there yet.
    assert_eq!(recorded_in(&default), default);
    let mut recorder = Recorder::open(&other);
    run(&mut recorder, START, START + 10, sample(10, 1, 0));
    assert_eq!(recorded_in(&default), other);

    // The default service took over since.
    announce(&default, &default).unwrap();
    let mut recorder = Recorder::open(&default);
    run(&mut recorder, START + 7, START + 9, sample(10, 1, 0));
    assert_eq!(recorded_in(&default), default);
}

#[test]
fn a_relative_directory_note_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(ELSEWHERE_FILE), "elsewhere").unwrap();
    assert_eq!(recorded_in(dir.path()), dir.path());
}
