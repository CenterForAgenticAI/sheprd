use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    RailTone,
    load_watch::{LoadNews, Metric},
};

use crate::watch::load::{EVERY, LIFETIME, LoadWatch, system};

/// A watch reading what the returned cell holds.
fn reading(percent: Option<f32>) -> (LoadWatch, Arc<Mutex<Option<f32>>>) {
    let cell = Arc::new(Mutex::new(percent));
    let read = Arc::clone(&cell);
    let watch = LoadWatch::new(Metric::Cpu, Box::new(move || *read.lock().unwrap()));
    (watch, cell)
}

/// Polls each time a reading is due, `count` times; the first news.
fn run(watch: &mut LoadWatch, now: &mut Instant, count: usize) -> Option<LoadNews> {
    (0..count).find_map(|_| {
        *now += EVERY;
        watch.poll(*now)
    })
}

#[test]
fn it_tells_once_when_the_average_over_the_whole_time_is_below() {
    let (mut watch, cpu) = reading(Some(90.));
    let mut now = Instant::now();
    assert_eq!(watch.deadline(), None, "reads nothing until asked");
    watch.watch(40, 30, now);
    assert_eq!(watch.deadline(), Some(now + EVERY));
    assert_eq!(run(&mut watch, &mut now, 20), None);
    *cpu.lock().unwrap() = Some(39.6);
    assert_eq!(run(&mut watch, &mut now, 5), None, "not for long enough");
    let fell = LoadNews::Fell {
        metric: Metric::Cpu,
        average: 39,
        seconds: 30,
        below: 40,
    };
    assert_eq!(run(&mut watch, &mut now, 1), Some(fell));
    assert_eq!(watch.listed(), None);
    assert_eq!(watch.deadline(), None);
    assert_eq!(run(&mut watch, &mut now, 20), None);
}

#[test]
fn a_short_spike_only_waits_for_its_end() {
    let (mut watch, cpu) = reading(Some(10.));
    let mut now = Instant::now();
    watch.watch(40, 30, now);
    assert_eq!(run(&mut watch, &mut now, 5), None);
    *cpu.lock().unwrap() = Some(95.);
    assert_eq!(run(&mut watch, &mut now, 1), None, "busy right now");
    *cpu.lock().unwrap() = Some(10.);
    assert!(run(&mut watch, &mut now, 1).is_some());
}

#[test]
fn the_average_covers_the_time_asked_for_and_no_more() {
    let (mut watch, cpu) = reading(Some(0.));
    let mut now = Instant::now();
    watch.watch(40, 11, now);
    assert_eq!(run(&mut watch, &mut now, 1), None);
    *cpu.lock().unwrap() = Some(90.);
    assert_eq!(run(&mut watch, &mut now, 1), None);
    // 30% over the 15 seconds read, but 41% over the last 11.
    *cpu.lock().unwrap() = Some(0.);
    assert_eq!(run(&mut watch, &mut now, 1), None);
    let news = run(&mut watch, &mut now, 1);
    let Some(LoadNews::Fell { average, .. }) = news else {
        panic!("{news:?}");
    };
    assert_eq!(average, 8, "one second of 90% in 11");
}

#[test]
fn use_that_cannot_be_read_is_not_idle() {
    let (mut watch, cpu) = reading(None);
    let mut now = Instant::now();
    watch.watch(40, 10, now);
    assert_eq!(watch.listed().unwrap().status, "measuring\u{2026}");
    assert_eq!(run(&mut watch, &mut now, 10), None);
    let listed = watch.listed().unwrap();
    assert_eq!(listed.status, "cannot read CPU use");
    assert_eq!(listed.tone, RailTone::Warning);
    *cpu.lock().unwrap() = Some(10.);
    assert_eq!(run(&mut watch, &mut now, 1), None);
    assert!(run(&mut watch, &mut now, 1).is_some());
}

#[test]
fn the_rail_changes_at_most_every_thirty_seconds() {
    let (mut watch, cpu) = reading(Some(83.4));
    let mut now = Instant::now();
    watch.watch(40, 30, now);
    run(&mut watch, &mut now, 1);
    assert_eq!(watch.listed().unwrap().status, "now 83%");
    *cpu.lock().unwrap() = Some(70.);
    run(&mut watch, &mut now, 5);
    assert_eq!(watch.listed().unwrap().status, "now 83%");
    run(&mut watch, &mut now, 1);
    assert_eq!(watch.listed().unwrap().status, "now 70%");
}

#[test]
fn a_day_of_a_busy_computer_is_told_and_ends_it() {
    let (mut watch, _cpu) = reading(Some(90.));
    let start = Instant::now();
    watch.watch(40, 30, start);
    assert_eq!(watch.poll(start + LIFETIME - Duration::from_secs(1)), None);
    assert_eq!(
        watch.poll(start + LIFETIME + EVERY),
        Some(LoadNews::StayedBusy {
            metric: Metric::Cpu,
            below: 40
        })
    );
    assert_eq!(watch.listed(), None);
}

#[test]
fn news_the_chat_could_not_take_is_offered_again_unless_stopped() {
    let (mut watch, _cpu) = reading(Some(10.));
    let mut now = Instant::now();
    watch.watch(40, 10, now);
    let news = run(&mut watch, &mut now, 2).unwrap();
    let later = now + Duration::from_secs(10);
    watch.hold(news, later);
    assert_eq!(watch.deadline(), Some(later));
    assert_eq!(watch.poll(now), None);
    assert_eq!(watch.poll(later), Some(news));
    watch.hold(news, later);
    watch.stop();
    assert_eq!(watch.poll(later), None);
}

#[test]
fn the_system_says_how_busy_it_is() {
    let mut sample = system(Metric::Cpu);
    sample();
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    let percent = sample().unwrap();
    assert!((0. ..=100.).contains(&percent), "{percent}");
}

#[test]
fn the_system_says_how_much_memory_is_in_use() {
    let percent = system(Metric::Memory)().unwrap();
    assert!(percent > 0. && percent <= 100., "{percent}");
}

#[test]
fn memory_news_names_memory_and_how_to_wait_again() {
    let mut watch = LoadWatch::new(Metric::Memory, Box::new(|| Some(55.)));
    let mut now = Instant::now();
    watch.watch(60, 10, now);
    let news = run(&mut watch, &mut now, 2).unwrap();
    let words = crate::watch::load::words(news);
    assert!(words.starts_with("Memory use is now 55%"), "{words}");
    assert!(words.contains("sheprd chat watch memory"), "{words}");
}
