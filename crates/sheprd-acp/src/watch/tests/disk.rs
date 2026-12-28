use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    RailTone,
    disk_watch::{DiskNews, GB},
};

use crate::watch::{
    disk::{DiskWatch, EVERY, STUCK, STUCK_CHECK, system},
    load::LIFETIME,
};

/// A watch reading what the returned cell holds.
fn reading(free: Option<u64>) -> (DiskWatch, Arc<Mutex<Option<u64>>>) {
    let cell = Arc::new(Mutex::new(free));
    let read = Arc::clone(&cell);
    let watch = DiskWatch::new(Arc::new(move |_: &Path| *read.lock().unwrap()));
    (watch, cell)
}

/// Starts the reading due at `now` and takes it once its thread answered.
fn look(watch: &mut DiskWatch, now: &mut Instant) -> Option<DiskNews> {
    let before = watch.deadline();
    let give_up = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(news) = watch.poll(Path::new("/"), *now) {
            return Some(news);
        }
        let next = watch.deadline().unwrap();
        // Only a reading that was taken waits so long for the next.
        if before != Some(next) && next == *now + EVERY {
            *now = next;
            return None;
        }
        assert!(Instant::now() < give_up, "no reading");
        std::thread::sleep(Duration::from_millis(1));
        *now = next;
    }
}

#[test]
fn it_tells_once_when_enough_is_free() {
    let (mut watch, free) = reading(Some(23 * GB));
    let mut now = Instant::now();
    assert_eq!(watch.deadline(), None, "reads nothing until asked");
    watch.watch(50, now);
    assert_eq!(watch.listed().unwrap().status, "measuring\u{2026}");
    assert_eq!(look(&mut watch, &mut now), None);
    assert_eq!(watch.listed().unwrap().status, "now 23 GB");
    *free.lock().unwrap() = Some(50 * GB - 1);
    assert_eq!(look(&mut watch, &mut now), None, "a byte short");
    *free.lock().unwrap() = Some(50 * GB);
    let freed = DiskNews::Freed {
        free: 50,
        wanted: 50,
    };
    assert_eq!(look(&mut watch, &mut now), Some(freed));
    assert_eq!(watch.listed(), None);
    assert_eq!(watch.deadline(), None);
}

#[test]
fn space_that_cannot_be_read_is_not_free() {
    let (mut watch, _free) = reading(None);
    let mut now = Instant::now();
    watch.watch(1, now);
    assert_eq!(look(&mut watch, &mut now), None);
    let listed = watch.listed().unwrap();
    assert_eq!(listed.status, "cannot read disk space");
    assert_eq!(listed.tone, RailTone::Warning);
}

#[test]
fn a_day_of_a_full_disk_is_told_even_when_a_reading_hangs() {
    let (hold, held) = std::sync::mpsc::channel::<()>();
    let held = Mutex::new(held);
    let mut watch = DiskWatch::new(Arc::new(move |_: &Path| {
        let _ = held.lock().unwrap().recv();
        None
    }));
    let start = Instant::now();
    watch.watch(50, start);
    assert_eq!(watch.poll(Path::new("/"), start), None);
    assert_eq!(
        watch.poll(Path::new("/"), start + LIFETIME),
        Some(DiskNews::StayedFull { wanted: 50 })
    );
    drop(hold);
}

#[test]
fn news_the_chat_could_not_take_is_offered_again_unless_stopped() {
    let (mut watch, _free) = reading(Some(60 * GB));
    let mut now = Instant::now();
    watch.watch(50, now);
    let news = look(&mut watch, &mut now).unwrap();
    let later = now + Duration::from_secs(10);
    watch.hold(news, later);
    assert_eq!(watch.poll(Path::new("/"), now), None);
    assert_eq!(watch.poll(Path::new("/"), later), Some(news));
    watch.hold(news, later);
    watch.stop();
    assert_eq!(watch.poll(Path::new("/"), later), None);
}

#[test]
fn the_system_says_what_is_free() {
    // As a chat's folder is resolved: a `\\?\` path on Windows.
    let here = std::env::current_dir().unwrap().canonicalize().unwrap();
    assert!(system(&here).is_some());
    assert_eq!(system(&here.join("no such folder")), None);
}

#[test]
fn watches_one_after_another_share_a_reading_that_hangs() {
    let (hold, held) = std::sync::mpsc::channel::<()>();
    let held = Mutex::new(held);
    let started = Arc::new(Mutex::new(0));
    let count = Arc::clone(&started);
    let mut watch = DiskWatch::new(Arc::new(move |_: &Path| {
        *count.lock().unwrap() += 1;
        let _ = held.lock().unwrap().recv();
        Some(60 * GB)
    }));
    let mut now = Instant::now();
    for _ in 0..5 {
        watch.watch(50, now);
        assert_eq!(watch.poll(Path::new("/"), now), None);
        watch.stop();
    }
    watch.watch(50, now);
    hold.send(()).unwrap();
    assert!(look(&mut watch, &mut now).is_some());
    assert_eq!(*started.lock().unwrap(), 1);
}

#[test]
fn a_new_watch_takes_no_reading_from_before_it() {
    let (mut watch, free) = reading(Some(60 * GB));
    let mut now = Instant::now();
    watch.watch(50, now);
    assert_eq!(watch.poll(Path::new("/"), now), None);
    watch.stop();
    // Long enough for the reading of the stopped watch to be done.
    std::thread::sleep(Duration::from_millis(200));
    *free.lock().unwrap() = Some(10 * GB);
    watch.watch(50, now);
    assert_eq!(look(&mut watch, &mut now), None);
    assert_eq!(watch.listed().unwrap().status, "now 10 GB");
}

#[test]
fn a_reading_that_hangs_replaces_the_figure_until_it_answers() {
    let (answer, answers) = std::sync::mpsc::channel::<u64>();
    let answers = Mutex::new(answers);
    let mut watch = DiskWatch::new(Arc::new(move |_: &Path| {
        answers.lock().unwrap().recv().ok()
    }));
    let folder = Path::new("/");
    let mut now = Instant::now();
    watch.watch(50, now);
    answer.send(23 * GB).unwrap();
    assert_eq!(look(&mut watch, &mut now), None);
    // The next one hangs.
    assert_eq!(watch.poll(folder, now), None);
    let just_before = now + STUCK - Duration::from_millis(1);
    assert_eq!(watch.poll(folder, just_before), None);
    assert_eq!(watch.listed().unwrap().status, "now 23 GB");
    let stuck = now + STUCK;
    now = watch.deadline().unwrap().max(stuck);
    assert_eq!(watch.poll(folder, now), None);
    let listed = watch.listed().unwrap();
    assert_eq!(listed.status, "cannot read disk space");
    assert_eq!(listed.tone, RailTone::Warning);
    assert_eq!(
        watch.deadline(),
        Some(now + STUCK_CHECK),
        "looks less often"
    );
    // Once it answers, the wait goes on where it was.
    answer.send(60 * GB).unwrap();
    now += STUCK_CHECK;
    let freed = DiskNews::Freed {
        free: 60,
        wanted: 50,
    };
    assert_eq!(look(&mut watch, &mut now), Some(freed));
}
