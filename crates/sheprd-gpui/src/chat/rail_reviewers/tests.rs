use crate::chat::rail_reviewers::*;

fn key(url: &str) -> Key {
    Key::new(url, "mona")
}

const URL: &str = "https://github.com/example/project/pull/8";

fn reviewer(login: &str, verdict: Verdict) -> Reviewer {
    Reviewer {
        id: Some(format!("U_{login}")),
        login: login.into(),
        name: login.into(),
        avatar: None,
        bot: false,
        unresolved: 0,
        verdict,
    }
}

#[test]
fn a_failed_read_keeps_the_names_and_waits_longer() {
    let start = Instant::now();
    let mut reviewers = Reads::default();
    assert!(reviewers.due(&key(URL), Pace::default(), start));
    let maya = vec![reviewer("maya", Verdict::Approved)];
    reviewers.finish(key(URL), Some(maya.clone()), start);
    assert!(!reviewers.due(&key(URL), Pace::default(), start));
    assert!(reviewers.due(&key(&URL.to_uppercase()), Pace::default(), start + EVERY));
    reviewers.finish(key(URL), None, start + EVERY);
    assert_eq!(*reviewers.get(&key(URL)), *maya);
    assert!(!reviewers.due(&key(URL), Pace::default(), start + EVERY * 2));
    assert!(reviewers.due(&key(URL), Pace::default(), start + EVERY + RETRY));
}

#[test]
fn the_oldest_read_makes_room() {
    let start = Instant::now();
    let mut reviewers = Reads::default();
    for index in 0..=MAX_KEPT {
        let at = start + Duration::from_secs(index as u64);
        reviewers.finish(
            key(&format!("{URL}{index}")),
            Some(vec![reviewer("maya", Verdict::Waiting)]),
            at,
        );
    }
    assert_eq!(reviewers.read.len(), MAX_KEPT);
    assert!(reviewers.get(&key(&format!("{URL}0"))).is_empty());
}

#[test]
fn only_a_known_person_can_be_asked() {
    let mut reviewers = RailReviewers::default();
    let mut app = reviewer("greptile-apps", Verdict::Commented);
    app.id = None;
    reviewers.shared.borrow_mut().finish(
        key(URL),
        Some(vec![app, reviewer("maya", Verdict::ChangesRequested)]),
        Instant::now(),
    );
    let target = || Target::try_from(&crate::pull_request::fixture().unwrap()).unwrap();
    let token = || ServerToken::github(Arc::new("fixture-token".into()));
    assert!(
        reviewers
            .ask(target(), key(URL), "greptile-apps", token())
            .is_err()
    );
    assert!(
        reviewers
            .ask(target(), key(URL), "nobody", token())
            .is_err()
    );
    assert!(reviewers.ask(target(), key(URL), "maya", token()).is_ok());
    assert!(reviewers.asking(URL, "maya"));
    assert!(
        reviewers.ask(target(), key(URL), "maya", token()).is_err(),
        "one at a time"
    );
}

#[test]
fn a_read_from_before_the_request_does_not_undo_it() {
    let now = Instant::now();
    let mut reviewers = Reads::default();
    let before = || Some(vec![reviewer("maya", Verdict::ChangesRequested)]);
    reviewers.finish(key(URL), before(), now);
    reviewers.start(&key(URL));
    assert_eq!(reviewers.asked(&key(URL), "maya".into()), "maya");
    reviewers.finish(key(URL), before(), now);
    assert_eq!(reviewers.get(&key(URL))[0].verdict, Verdict::Waiting);
    assert!(
        reviewers.due(&key(URL), Pace::default(), now + EVERY),
        "it is read again"
    );

    // One that began after it is the newer answer.
    reviewers.start(&key(URL));
    reviewers.finish(key(URL), before(), now + EVERY);
    assert_eq!(
        reviewers.get(&key(URL))[0].verdict,
        Verdict::ChangesRequested
    );
    // Dropped from the cache meanwhile, it is still named.
    assert_eq!(
        reviewers.asked(&key("https://example.com"), "maya".into()),
        "maya"
    );
}

#[test]
fn webhooks_replace_the_timer_and_a_review_is_read_at_once() {
    use sheprd_chat_protocol::nudge::{Kind, Target};
    let pull = sheprd_chat_protocol::PullRequest::parse(URL).unwrap();
    let mut reviewers = Reads::default();
    let now = Instant::now();
    reviewers.finish(key(URL), Some(Vec::new()), now);
    reviewers.cover(&BTreeSet::from([pull.repo.to_ascii_lowercase()]));
    assert!(!reviewers.due(&key(URL), Pace::default(), now + EVERY));
    assert!(reviewers.due(&key(URL), Pace::default(), now + COVERED));
    let review = Nudge::new(&pull.repo, Kind::Review, Target::Pull(pull.number)).unwrap();
    reviewers.nudge(1, &review);
    assert!(!reviewers.due(&key(URL), Pace::default(), now));
    assert!(reviewers.due(&key(URL), Pace::default(), now + nudge::FLOOR));
    reviewers.start(&key(URL));
    reviewers.finish(key(URL), Some(Vec::new()), now);
    assert!(
        !reviewers.due(&key(URL), Pace::default(), now + EVERY),
        "read once for it"
    );
}

#[test]
fn a_review_during_the_first_read_schedules_one_refresh_only_for_that_pull() {
    use sheprd_chat_protocol::nudge::{Kind, Target};
    let now = Instant::now();
    let mut reads = Reads::default();
    let first = key(URL);
    let other = key("https://github.com/example/project/pull/9");
    reads.cover(&BTreeSet::from(["example/project".into()]));
    reads.start(&first);
    reads.start(&other);
    let event = Nudge::new("example/project", Kind::Review, Target::Pull(8)).unwrap();
    reads.nudge(1, &event);
    reads.finish(first.clone(), Some(Vec::new()), now);
    reads.finish(other.clone(), Some(Vec::new()), now);
    let soon = now + nudge::FLOOR;
    assert!(!reads.due(&first, Pace::default(), now));
    assert!(reads.due(&first, Pace::default(), soon));
    assert!(!reads.due(&other, Pace::default(), soon));
    reads.start(&first);
    reads.nudge(1, &event);
    reads.finish(first.clone(), Some(Vec::new()), soon);
    assert!(!reads.due(&first, Pace::default(), soon + EVERY));
}

#[test]
fn one_accounts_failure_does_not_hide_anothers_reviewers() {
    let now = Instant::now();
    let mut reads = Reads::default();
    let a = key(URL);
    let b = Key::new(URL, "other");
    reads.start(&a);
    assert!(!reads.due(&a, Pace::default(), now));
    assert!(reads.due(&b, Pace::default(), now));
    reads.finish(a.clone(), None, now);
    assert!(!reads.due(&a, Pace::default(), now));
    assert!(reads.due(&b, Pace::default(), now));
    let maya = reviewer("maya", Verdict::Approved);
    reads.start(&b);
    reads.finish(b.clone(), Some(vec![maya.clone()]), now);
    assert!(reads.get(&a).is_empty());
    assert_eq!(&*reads.get(&b), &[maya]);
    assert!(reads.due(&b, Pace::default(), now + EVERY));
    assert!(!reads.due(&a, Pace::default(), now + EVERY));
}
