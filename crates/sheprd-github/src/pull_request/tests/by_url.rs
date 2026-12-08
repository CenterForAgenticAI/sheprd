use super::*;
use crate::pull_request::{ReviewDecision, Tone, View};

#[test]
fn a_pull_request_is_found_by_its_address_whichever_checkout_asked() {
    let mut cache = Cache::default();
    let input = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };
    assert!(
        cache
            .by_url("https://github.com/example/project/pull/8")
            .is_none()
    );
    cache.seed(input, fixture().unwrap(), Instant::now());
    let found = cache.by_url("https://github.com/Example/Project/pull/8");
    assert_eq!(found.map(|pr| pr.number), Some(8));
    assert!(
        cache
            .by_url("https://github.com/example/project/pull/9")
            .is_none()
    );
}

#[test]
fn two_checkout_inputs_for_the_same_pr_read_one_stored_status() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let by_dir = Input {
        checkout: Some("/worktrees/feature".into()),
        repo_key: None,
        branch: "feature".into(),
    };
    let by_key = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };
    let mut stale = fixture().unwrap();
    stale.state = State::Open;
    stale.merge_state_status = MergeState::Dirty;
    assert_eq!(stale.tone(), Tone::Attention);

    let mut fresh = fixture().unwrap();
    fresh.state = State::Open;
    fresh.merge_state_status = MergeState::Clean;
    fresh.review_decision = ReviewDecision::Approved;
    fresh.status_check_rollup = Some(Vec::new());
    assert_eq!(fresh.tone(), Tone::Ready);

    cache.seed(by_dir.clone(), stale, now);
    cache.seed(by_key.clone(), fresh, now + Duration::from_secs(30));

    let view = View::default();
    assert_eq!(
        cache.store.borrow().pull_requests.len(),
        1,
        "PR status is stored once for the view and branch"
    );
    assert_eq!(
        cache.peek_input(&view, &by_dir).map(|pr| pr.tone()),
        Some(Tone::Ready),
        "updating via repo_key updates the directory-keyed entry too"
    );
    assert_eq!(
        cache.peek_input(&view, &by_key).map(|pr| pr.tone()),
        Some(Tone::Ready)
    );
    assert_eq!(
        cache
            .by_url("https://github.com/example/project/pull/8")
            .map(|pr| pr.tone()),
        Some(Tone::Ready)
    );

    // Dropping one checkout entry keeps the shared PR while the other stays,
    // and dropping both prunes the stored PR record cleanly.
    cache.retain(|input| input == &by_key);
    assert_eq!(cache.store.borrow().pull_requests.len(), 1);
    assert_eq!(
        cache.peek_input(&view, &by_key).map(|pr| pr.tone()),
        Some(Tone::Ready)
    );
    cache.retain(|_| false);
    assert!(cache.store.borrow().pull_requests.is_empty());
}

#[test]
fn by_url_returns_the_freshest_status_across_views() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let input = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };

    let mut older = fixture().unwrap();
    older.merge_state_status = MergeState::Dirty;
    assert_eq!(older.tone(), Tone::Attention);
    cache.scope(
        (0, 1, "local".into()),
        Arc::new("token".into()),
        "user",
        Origin::Local,
    );
    cache.seed(input.clone(), older, now);

    let mut newer = fixture().unwrap();
    newer.merge_state_status = MergeState::Clean;
    newer.review_decision = ReviewDecision::Approved;
    newer.status_check_rollup = Some(Vec::new());
    assert_eq!(newer.tone(), Tone::Ready);
    cache.scope(
        (1, 1, "ssh".into()),
        Arc::new("token".into()),
        "user",
        Origin::Ssh("box".into()),
    );
    cache.seed(input, newer, now + Duration::from_secs(60));

    assert_eq!(
        cache
            .by_url("https://github.com/example/project/pull/8")
            .map(|pr| pr.tone()),
        Some(Tone::Ready)
    );
}
