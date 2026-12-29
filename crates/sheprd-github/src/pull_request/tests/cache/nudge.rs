//! Nudges bring a lookup forward, never past a failure's or a pause's wait.
use super::*;
use crate::pull_request::PullRequest;
use crate::pull_request::store::NUDGE_FLOOR;

const ALL: fn(&Input, Option<&str>, Option<&PullRequest>) -> bool = |_, _, _| true;

/// Whether a poll at `now` asks about `name`.
fn asked(peer: &mut Peer, name: &str, now: Instant) -> bool {
    peer.cache.schedule([input(name)], now);
    peer.cache.poll(now);
    let store = peer.cache.store.borrow();
    store
        .asking
        .iter()
        .any(|(_, asking)| *asking == input(name))
}

#[test]
fn a_nudge_asks_at_once_even_from_an_idle_window_but_not_twice() {
    let mut peer = Peer::new();
    let start = Instant::now();
    peer.cache.seed(input("quiet"), fixture().unwrap(), start);
    peer.cache.idle = true;
    let now = start + NUDGE_FLOOR;
    assert!(!asked(&mut peer, "quiet", now));
    // One about something else.
    peer.cache
        .nudge(1, |_, _, pr| pr.is_some_and(|pr| pr.number != 8), now);
    assert!(!asked(&mut peer, "quiet", now));
    peer.cache
        .nudge(2, |_, _, pr| pr.is_some_and(|pr| pr.number == 8), now);
    assert!(asked(&mut peer, "quiet", now));
    peer.complete(now, Ok(Some(fixture().unwrap())), None);
    // Another window passes the same one on.
    let later = now + NUDGE_FLOOR;
    peer.cache.nudge(2, ALL, later);
    assert!(!asked(&mut peer, "quiet", later));
}

#[test]
fn nudges_leave_a_little_time_between_two_reads() {
    let mut peer = Peer::new();
    let now = Instant::now();
    peer.cache.seed(input("busy"), fixture().unwrap(), now);
    peer.cache.nudge(1, ALL, now);
    assert!(!asked(&mut peer, "busy", now));
    assert!(asked(&mut peer, "busy", now + NUDGE_FLOOR));
}

#[test]
fn one_that_comes_during_a_read_asks_once_more() {
    let mut peer = Peer::new();
    let start = Instant::now();
    peer.cache.seed(input("busy"), fixture().unwrap(), start);
    let now = start + NUDGE_FLOOR;
    peer.cache.nudge(1, ALL, now);
    assert!(asked(&mut peer, "busy", now));
    peer.cache.nudge(2, ALL, now);
    peer.complete(now, Ok(Some(fixture().unwrap())), None);
    assert!(!asked(&mut peer, "busy", now));
    let now = now + NUDGE_FLOOR;
    assert!(asked(&mut peer, "busy", now));
    peer.complete(now, Ok(Some(fixture().unwrap())), None);
    assert!(!asked(&mut peer, "busy", now + NUDGE_FLOOR));
}

#[test]
fn a_nudge_waits_out_a_rate_limit_and_a_failure() {
    let mut peer = Peer::new();
    let start = Instant::now();
    peer.cache.seed(input("quiet"), fixture().unwrap(), start);
    let now = start + NUDGE_FLOOR;
    peer.cache
        .seed_rate_limit("fixture", now + Duration::from_secs(600));
    peer.cache.nudge(1, ALL, now);
    assert!(!asked(&mut peer, "quiet", now));
    let now = now + Duration::from_secs(600);
    assert!(asked(&mut peer, "quiet", now));
    peer.complete(now, Err(Error::Status(502)), None);
    peer.cache.nudge(2, ALL, now + NUDGE_FLOOR);
    assert!(!asked(&mut peer, "quiet", now + NUDGE_FLOOR));
}

#[test]
fn a_nudge_is_given_the_repository_a_lookup_found() {
    let mut peer = Peer::new();
    let start = Instant::now();
    let of = |repo: &'static str| {
        move |_: &Input, found: Option<&str>, _: Option<&PullRequest>| found == Some(repo)
    };
    peer.cache.refresh(input("fix"), start);
    peer.cache.poll(start);
    let (generation, inputs, _, _, _) = peer.incoming.try_recv().unwrap();
    let mut batch = answered(input("fix"), Ok(None));
    batch.routes = vec![(
        input("fix"),
        crate::pull_request::batch::Route {
            repository: Some("org/app".into()),
            account: "fixture".into(),
        },
    )];
    assert_eq!(inputs, [input("fix")]);
    peer.outgoing.send((generation, batch)).unwrap();
    peer.cache.poll(start);

    let now = start + NUDGE_FLOOR;
    peer.cache.nudge(1, of("org/other"), now);
    assert!(!asked(&mut peer, "fix", now), "another repository's branch");
    peer.cache.nudge(2, of("org/app"), now);
    assert!(asked(&mut peer, "fix", now));
    // A later answer that could not tell keeps what was found.
    peer.complete(now, Ok(None), None);
    let now = now + NUDGE_FLOOR;
    peer.cache.nudge(3, of("org/app"), now);
    assert!(asked(&mut peer, "fix", now));
}

#[test]
fn a_repository_webhooks_report_on_is_asked_about_less_often() {
    use crate::pull_request::MergeState;
    use crate::pull_request::cache::{COVERED_STRETCH, QUIET_REFRESH, REFRESH};
    let covered = std::collections::BTreeSet::from(["org/app".to_owned()]);
    let mut peer = Peer::new();
    let start = Instant::now();
    let answer = |peer: &mut Peer, merge| {
        let mut pr = fixture().unwrap();
        pr.merge_state_status = merge;
        peer.cache.seed(input("fix"), pr, start);
        let mut store = peer.cache.store.borrow_mut();
        let view = peer.cache.view.clone();
        let entry = store.entry_mut(&view, &input("fix")).unwrap();
        entry.repository = Some("Org/App".into());
        entry.due = start + REFRESH;
    };
    answer(&mut peer, MergeState::Clean);
    peer.cache.cover(&covered);
    assert!(!asked(&mut peer, "fix", start + REFRESH));
    // A nudge still asks at once.
    peer.cache.nudge(1, ALL, start + REFRESH);
    assert!(asked(&mut peer, "fix", start + REFRESH));

    let mut peer = Peer::new();
    answer(&mut peer, MergeState::Clean);
    peer.cache.cover(&covered);
    assert!(asked(&mut peer, "fix", start + REFRESH * COVERED_STRETCH));

    // No delivery says when GitHub worked out whether it can merge, and
    // once webhooks stop the timer is back.
    for (merge, covered) in [
        (MergeState::Unknown, covered),
        (MergeState::Clean, Default::default()),
    ] {
        let mut peer = Peer::new();
        answer(&mut peer, merge);
        peer.cache.cover(&covered);
        assert!(asked(&mut peer, "fix", start + REFRESH));
    }
    assert!(QUIET_REFRESH * COVERED_STRETCH <= Duration::from_secs(15 * 60));
}

#[test]
fn a_short_allowance_slows_lookups_and_a_refusal_elsewhere_pauses_them() {
    use crate::pull_request::cache::{IDLE_STRETCH, REFRESH};
    use sheprd_client::github_calls::Pace;
    let start = Instant::now();
    let seeded = |stretch, refused| {
        let mut peer = Peer::new();
        peer.cache.seed(input("fix"), fixture().unwrap(), start);
        let token = peer.cache.token.clone().unwrap();
        let paces: Vec<_> = token
            .logins()
            .map(|login| (login.to_owned(), Pace { stretch, refused }))
            .collect();
        peer.cache
            .store
            .borrow_mut()
            .entry_mut(&peer.cache.view, &input("fix"))
            .unwrap()
            .account = Some("fixture".into());
        peer.cache.apply_paces(paces, start);
        peer
    };
    let mut peer = seeded(2., None);
    assert!(!asked(&mut peer, "fix", start + REFRESH));
    // Someone who asks is not kept waiting.
    peer.cache.nudge(1, ALL, start + REFRESH);
    assert!(asked(&mut peer, "fix", start + REFRESH));
    assert!(asked(&mut seeded(2., None), "fix", start + REFRESH * 2));
    // Never so slow that an answer stops counting as live.
    let latest = start + REFRESH * IDLE_STRETCH;
    assert!(asked(&mut seeded(8., None), "fix", latest));

    let refusal = Duration::from_secs(600);
    let mut peer = seeded(1., Some(refusal));
    assert!(!asked(&mut peer, "fix", start + REFRESH));
    assert!(asked(&mut peer, "fix", start + refusal));
}

#[test]
fn a_commit_status_still_to_come_keeps_the_usual_timer() {
    use crate::pull_request::{MergeState, cache::REFRESH};
    let covered = std::collections::BTreeSet::from(["org/app".to_owned()]);
    let start = Instant::now();
    for (kind, asked_soon) in [("StatusContext", true), ("CheckRun", false)] {
        let mut pr = fixture().unwrap();
        pr.merge_state_status = MergeState::Clean;
        pr.status_check_rollup = serde_json::from_value(serde_json::json!([
            {"__typename": kind, "name": "ci", "state": "PENDING", "status": "IN_PROGRESS"}
        ]))
        .unwrap();
        assert_eq!(pr.awaits_status(), asked_soon);
        let mut peer = Peer::new();
        peer.cache.seed(input("fix"), pr, start);
        let view = peer.cache.view.clone();
        peer.cache
            .store
            .borrow_mut()
            .entry_mut(&view, &input("fix"))
            .unwrap()
            .repository = Some("org/app".into());
        peer.cache.cover(&covered);
        assert_eq!(asked(&mut peer, "fix", start + REFRESH), asked_soon);
    }
}

#[test]
fn layers_a_read_could_not_get_still_show_but_let_nothing_merge() {
    use crate::pull_request::{Verdict, ready_stacked_fixture};
    let start = Instant::now();
    let full = ready_stacked_fixture().unwrap();
    let mut unread = full.clone();
    unread.omit_stack_layers();
    let mut pushed = unread.clone();
    pushed.head_ref_oid = "f".repeat(40);
    let peer = Peer::new();
    let view = peer.cache.view.clone();
    // How many layers show, the verdict, and whether it may merge or queue.
    let kept = |pr: &PullRequest| {
        let mut store = peer.cache.store.borrow_mut();
        let due = start + Duration::from_secs(60);
        let value = Some(Some(pr.clone()));
        store.record(&view, input("fix"), value, None, (start, due));
        let pr = store.value(store.entry(&view, &input("fix")).unwrap());
        let pr = pr.unwrap();
        let (stack, position) = pr.stack().unwrap();
        let allowed = (pr.stack_mergeable(), pr.stack_known());
        (stack.layers.len(), stack.verdict(position), allowed)
    };
    let ready = Verdict::Ready { count: 2 };
    assert_eq!(kept(&full), (4, ready, (true, true)));
    // Twice: what was kept once is no fresher the next time.
    for _ in 0..2 {
        assert_eq!(kept(&unread), (4, Verdict::Unread, (false, false)));
    }
    assert_eq!(kept(&full), (4, ready, (true, true)), "read again");
    assert_eq!(kept(&pushed), (0, Verdict::Unread, (false, false)));
}
