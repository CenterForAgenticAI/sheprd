use super::*;

#[test]
fn indicator_counts_down_expires_and_is_scoped_to_the_account() {
    let mut peer = Peer::new();
    let now = Instant::now();
    peer.cache.schedule([input("limited")], now);
    peer.cache.poll(now);
    peer.complete(
        now,
        Err(Error::RateLimit { reset: None }),
        Some(Duration::from_secs(120)),
    );
    assert_eq!(
        peer.cache.rate_limit_wait("fixture", now),
        Some(Duration::from_secs(120))
    );
    assert_eq!(peer.cache.rate_limit_wait("other", now), None);
    assert!(
        peer.cache.poll(now + Duration::from_secs(60)),
        "countdown redraws without a reply"
    );
    assert_eq!(
        peer.cache
            .rate_limit_wait("fixture", now + Duration::from_secs(60)),
        Some(Duration::from_secs(60))
    );
    assert!(peer.cache.poll(now + Duration::from_secs(120)));
    assert_eq!(
        peer.cache
            .rate_limit_wait("fixture", now + Duration::from_secs(120)),
        None
    );
}

#[test]
fn permission_pause_is_not_a_rate_limit_and_signout_clears_the_dot() {
    let mut peer = Peer::new();
    let now = Instant::now();
    peer.cache.store.borrow_mut().set_pause(
        "fixture",
        now + ERROR_BACKOFF,
        Some(&Error::Forbidden),
    );
    assert_eq!(peer.cache.rate_limit_wait("fixture", now), None);
    peer.cache.seed_rate_limit("fixture", now + ERROR_BACKOFF);
    assert!(peer.cache.rate_limit_wait("fixture", now).is_some());
    peer.cache.clear();
    assert_eq!(peer.cache.rate_limit_wait("fixture", now), None);
}

#[test]
fn suspended_cache_advances_the_countdown_without_dispatching() {
    let mut peer = Peer::new();
    let now = Instant::now();
    let until = now + Duration::from_secs(120);
    peer.cache.seed_rate_limit("fixture", until);
    peer.cache.schedule([input("waiting")], now);
    peer.cache.poll_countdown(now);
    peer.cache.suspend();
    assert!(peer.cache.poll_countdown(now + Duration::from_secs(60)));
    assert!(!peer.cache.poll_countdown(now + Duration::from_secs(61)));
    assert!(!peer.cache.poll_countdown(until - Duration::from_millis(1)));
    assert!(
        peer.cache.poll_countdown(until),
        "expiry redraws even in the last partial second"
    );
    assert_eq!(peer.cache.rate_limit_wait("fixture", until), None);
    assert!(!peer.cache.poll_countdown(until + Duration::from_secs(1)));
    assert!(
        peer.incoming.try_recv().is_err(),
        "the display clock must not wake a suspended worker"
    );
}

#[test]
fn a_shared_pause_keeps_the_original_check_time_and_visible_status() {
    let mut peer = Peer::new();
    let now = Instant::now();
    let age = Duration::from_secs(330);
    let cooldown = Duration::from_secs(120);
    let key = input("limited");
    peer.cache.schedule([key.clone()], now);
    peer.cache.poll(now);
    let (generation, inputs, _, _, _) = peer.incoming.try_recv().unwrap();
    peer.outgoing
        .send((
            generation,
            Batch {
                cached: vec![crate::pull_request::shared::Cached {
                    input: key.clone(),
                    age,
                    paused: Some(cooldown),
                }],
                found: vec![(key.clone(), Ok(Some(fixture().unwrap())))],
                paused: vec![Paused {
                    login: "fixture".into(),
                    cooldown,
                    inputs,
                }],
                ..Batch::default()
            },
        ))
        .unwrap();
    peer.cache.poll(now);
    let mut view = Lookup::default();
    peer.cache.present(&key, &mut view, now);
    assert_eq!(view.checked, Some(now - age));
    assert_eq!(view.value.unwrap().number, 8);
    assert!(view.message.unwrap().contains("GitHub rate limit reached"));
    assert_eq!(peer.cache.rate_limit_wait("fixture", now), Some(cooldown));
}

#[test]
fn restored_rate_limit_allows_only_missing_views_to_read_disk() {
    let mut peer = Peer::new();
    let now = Instant::now();
    let wait = Duration::from_secs(600);
    peer.cache.apply_paces(
        vec![(
            "fixture".into(),
            sheprd_client::github_calls::Pace {
                refused: Some(wait),
                ..Default::default()
            },
        )],
        now,
    );
    let warm = input("warm");
    let cold = input("cold");
    peer.cache.seed(warm.clone(), fixture().unwrap(), now);
    peer.cache.schedule([cold.clone()], now);
    peer.cache.refresh(warm.clone(), now);
    assert!(peer.cache.dispatch(now, true));
    let (_, inputs, _, _, paused) = peer.incoming.try_recv().unwrap();
    assert_eq!(inputs, [cold]);
    assert_eq!(paused.len(), 1);
    assert!(paused[0].rate_limited);
    assert_eq!(paused[0].until, now + wait);
    assert_eq!(peer.cache.queue.front(), Some(&warm));
}

#[test]
fn restored_authentication_failure_never_dispatches_a_saved_read() {
    let mut peer = Peer::new();
    let now = Instant::now();
    peer.cache.store.borrow_mut().set_pause(
        "fixture",
        now + ERROR_BACKOFF,
        Some(&Error::Authentication),
    );
    peer.cache.schedule([input("private")], now);
    peer.cache.dispatch(now, true);
    assert!(peer.incoming.try_recv().is_err());
}
