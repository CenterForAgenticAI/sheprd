use super::*;

/// Drives `plan` from `now` until it starts the app, finding it stopped each
/// time it looks, and returns when that was.
fn until_start(plan: &mut Plan, mut now: Instant) -> Instant {
    for _ in 0..10_000 {
        match plan.step(now) {
            Step::Start => return now,
            Step::Look => plan.looked(true, now),
            Step::Wait => {}
        }
        now += Duration::from_secs(1);
    }
    panic!("never started");
}

#[test]
fn the_app_starts_once_found_stopped_twice() {
    let mut plan = Plan::default();
    let now = Instant::now();
    assert_eq!(plan.step(now), Step::Look);
    plan.looked(true, now);
    assert_eq!(plan.step(now), Step::Wait);
    assert_eq!(plan.step(now + CHECK), Step::Start);
}

#[test]
fn a_desktop_that_just_came_up_gets_time_to_open_the_app_itself() {
    let mut plan = Plan::default();
    let now = Instant::now();
    plan.looked(false, now);
    assert_eq!(plan.step(now + CHECK), Step::Look, "no desktop yet");
    plan.looked(true, now + CHECK);
    assert_eq!(plan.step(now + CHECK), Step::Wait);
    // The login opened it meanwhile.
    plan.rest(true, now + CHECK * 2);
    assert_eq!(plan.step(now + CHECK * 3), Step::Look, "found stopped anew");
}

#[test]
fn an_app_that_keeps_crashing_is_tried_less_and_less_often() {
    let mut plan = Plan::default();
    let mut now = Instant::now();
    let mut waits = Vec::new();
    for _ in 0..12 {
        now = until_start(&mut plan, now);
        plan.started(now);
        // It ran for a moment, then crashed.
        plan.rest(true, now);
        let crashed = now + Duration::from_secs(1);
        now = until_start(&mut plan, crashed);
        waits.push(now - crashed);
        plan.started(now);
    }
    assert!(waits.windows(2).all(|pair| pair[0] <= pair[1]), "{waits:?}");
    assert!(*waits.last().unwrap() >= MAX_BACKOFF);
    assert!(*waits.last().unwrap() <= MAX_BACKOFF + CHECK * 2);
}

#[test]
fn an_app_that_ran_a_while_starts_again_promptly() {
    let mut plan = Plan::default();
    let now = until_start(&mut plan, Instant::now());
    plan.started(now);
    plan.rest(true, now);
    let killed = now + SETTLED;
    plan.rest(true, killed);
    let again = until_start(&mut plan, killed);
    assert!(again - killed <= CHECK * 2);
}

#[test]
fn a_quit_app_or_an_unwanted_one_is_left_closed() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths {
        state: dir.path().to_owned(),
        config: dir.path().to_owned(),
    };
    let mut keeper = Keeper::new(&paths, Path::new("/nonexistent/sheprd"));
    keeper.tick(false, Instant::now());
    assert!(keeper.work.is_none(), "off");
    sheprd_notify::keep::note_quit(dir.path()).unwrap();
    keeper.tick(true, Instant::now());
    assert!(keeper.work.is_none(), "quit");
    let running = sheprd_notify::keep::Running::hold(dir.path()).unwrap();
    keeper.tick(true, Instant::now());
    assert!(keeper.work.is_none(), "running");
    drop(running);
    keeper.tick(true, Instant::now());
    assert!(matches!(keeper.work, Some((Step::Look, _))), "killed");
}
