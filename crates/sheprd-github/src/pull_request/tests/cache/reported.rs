use super::*;
use crate::pull_request::{PullRequest, Reported, Tone, View};

fn reported(number: u64, tone: Tone) -> PullRequest {
    PullRequest::reported(&Reported {
        number,
        url: &format!("https://github.com/acme/api/pull/{number}"),
        title: "Reported",
        state: State::Open,
        tone,
        branch: "feature",
        head_oid: "",
        details: None,
    })
}

#[test]
fn a_devices_reported_answers_show_without_asking_github() {
    let now = Instant::now();
    let mut peer = Peer::new();
    let view = View {
        origin: Origin::Ssh("studio".into()),
        login: "@host".into(),
    };
    let first = input("feature");
    let second = input("other");
    peer.cache.report(
        &view,
        vec![
            (first.clone(), Some(reported(7, Tone::Ready))),
            (second.clone(), None),
        ],
        now,
    );
    assert_eq!(
        peer.cache.peek_input(&view, &first).map(|pr| pr.tone()),
        Some(Tone::Ready)
    );
    assert!(peer.cache.peek_input(&view, &second).is_none());
    // A finished answer of none tells apart from no answer at all.
    assert!(peer.cache.found_none(&view, &second));
    assert!(!peer.cache.found_none(&view, &first));
    assert!(
        peer.cache
            .holds(&view, [first.clone(), second.clone()].iter())
    );

    // Shown in place of lookups: the menus read it, and nothing is asked.
    assert!(peer.cache.show_reported(view.clone()));
    assert!(!peer.cache.show_reported(view.clone()));
    assert_eq!(peer.cache.get(&first).map(|pr| pr.number), Some(7));
    peer.cache.schedule([first.clone(), second.clone()], now);
    peer.cache.poll(now + Duration::from_secs(2));
    assert!(
        peer.incoming.try_recv().is_err(),
        "no lookup for a reported view"
    );

    // The next report replaces the last, forgetting what it leaves out.
    peer.cache.report(
        &view,
        vec![(first.clone(), Some(reported(7, Tone::Merged)))],
        now,
    );
    assert_eq!(
        peer.cache.get(&first).map(|pr| pr.tone()),
        Some(Tone::Merged)
    );
    assert!(peer.cache.lookup(&second).is_none());
    assert!(!peer.cache.found_none(&view, &second));
    assert!(
        !peer
            .cache
            .holds(&view, [first.clone(), second.clone()].iter())
    );

    // Signed-in lookups take over again once scoped.
    assert!(peer.cache.scope(
        (0, 1, String::new()),
        tokens(),
        "fixture",
        Origin::Ssh("studio".into())
    ));
    assert!(peer.cache.get(&first).is_none());
}

/// A device may not read every checkout its report should cover, such as one
/// in a repository only an account here sees.
#[test]
fn lookups_fill_in_for_checkouts_a_report_leaves_out() {
    let now = Instant::now();
    let mut peer = Peer::new();
    let origin = Origin::Ssh("studio".into());
    let host = View {
        origin: origin.clone(),
        login: "@host".into(),
    };
    let own = View {
        origin: origin.clone(),
        login: "fixture".into(),
    };
    let (answered, left_out) = (input("feature"), input("other"));
    peer.cache.report(
        &host,
        vec![(answered.clone(), Some(reported(7, Tone::Ready)))],
        now,
    );
    peer.cache
        .scope((0, 1, String::new()), tokens(), "fixture", origin);
    assert!(peer.cache.fill_in(Some(host.clone())));
    assert!(!peer.cache.fill_in(Some(host.clone())));
    assert!(peer.cache.stand_behind(&host, Some(own.clone())));
    assert!(!peer.cache.stand_behind(&host, Some(own)));

    // Only the checkout the device did not answer is asked about.
    peer.cache
        .schedule([answered.clone(), left_out.clone()], now);
    assert!(peer.cache.queue.iter().eq([&left_out]));
    // Nor does asking for the answered one again.
    peer.cache.queue.clear();
    peer.cache.refresh(answered.clone(), now);
    peer.cache.poll(now);
    assert!(peer.cache.active.is_empty());

    // What the lookup finds shows on the device's rows and in its menus,
    // also after the next report, and the device's own answers win.
    peer.cache
        .seed(left_out.clone(), reported(9, Tone::Ready), now);
    peer.cache
        .seed(answered.clone(), reported(8, Tone::Ready), now);
    peer.cache.report(
        &host,
        vec![(answered.clone(), Some(reported(7, Tone::Ready)))],
        now,
    );
    for (input, number) in [(&answered, 7), (&left_out, 9)] {
        let row = peer.cache.peek_input(&host, input).map(|pr| pr.number);
        assert_eq!(row, Some(number));
        assert_eq!(peer.cache.get(input).map(|pr| pr.number), Some(number));
    }
    assert!(!peer.cache.holds(&host, std::iter::once(&left_out)));

    // Signed out here, only the device's answers are left.
    assert!(peer.cache.stand_behind(&host, None));
    assert!(peer.cache.peek_input(&host, &left_out).is_none());
    assert!(peer.cache.peek_input(&host, &answered).is_some());
}

/// A pull request only another device reports carries no checks, so the chat
/// rail must read it from GitHub itself rather than treat the report as a
/// live lookup; and a lookup's own read wins over a fresher report.
#[test]
fn a_report_is_not_a_live_lookup_and_yields_to_one() {
    let now = Instant::now();
    let mut peer = Peer::new();
    let url = "https://github.com/acme/api/pull/7";
    let view = View {
        origin: Origin::Ssh("studio".into()),
        login: "@host".into(),
    };
    peer.cache.report(
        &view,
        vec![(input("feature"), Some(reported(7, Tone::Waiting)))],
        now,
    );
    assert!(!peer.cache.has_live(url), "a report is not a lookup");
    assert_eq!(
        peer.cache.by_url(url).map(|pr| pr.title.clone()),
        Some("Reported".into()),
        "with nothing better, the report still answers"
    );

    let mut read = reported(7, Tone::Ready);
    read.title = "Read".into();
    peer.cache.seed(input("feature"), read, now);
    // Reported again after the read: fresher, but without checks.
    peer.cache.report(
        &view,
        vec![(input("feature"), Some(reported(7, Tone::Waiting)))],
        now + Duration::from_secs(5),
    );
    assert!(peer.cache.has_live(url));
    assert_eq!(
        peer.cache.by_url(url).map(|pr| pr.title.clone()),
        Some("Read".into())
    );

    // A fresher report that it merged is news the read cannot have yet.
    peer.cache.report(
        &view,
        vec![(input("feature"), Some(reported(7, Tone::Merged)))],
        now + Duration::from_secs(10),
    );
    assert_eq!(
        peer.cache.by_url(url).map(|pr| pr.state),
        Some(State::Merged)
    );
}

/// A lookup no window refreshes any more, such as the signed-in view a
/// window left for its device's reports, must not freeze a pull request:
/// once its next read is overdue it is not live, and reports answer again.
#[test]
fn a_lookup_that_stopped_refreshing_yields_to_reports() {
    let now = Instant::now();
    let mut peer = Peer::new();
    let url = "https://github.com/acme/api/pull/7";
    let view = View {
        origin: Origin::Ssh("studio".into()),
        login: "@host".into(),
    };
    let mut read = reported(7, Tone::Ready);
    read.title = "Read".into();
    peer.cache.seed(input("feature"), read, now);
    assert!(peer.cache.show_reported(view.clone()));

    let later = now + Duration::from_secs(60);
    peer.cache.report(
        &view,
        vec![(input("feature"), Some(reported(7, Tone::Waiting)))],
        later,
    );
    let store = peer.cache.store.borrow();
    // Still on schedule: the read wins and the rail need not ask GitHub.
    assert!(store.live_by_url_at(url, later));
    assert_eq!(
        store.by_url_at(url, later).map(|pr| pr.title.clone()),
        Some("Read".into())
    );

    // Long overdue, even for an idle window: the report answers, and the
    // rail reads GitHub itself.
    let stale = now + Duration::from_secs(30 * 60);
    assert!(!store.live_by_url_at(url, stale));
    assert_eq!(
        store.by_url_at(url, stale).map(|pr| pr.title.clone()),
        Some("Reported".into())
    );
}

/// The sidebar reads a checkout's entry and a chat's rail reads the address:
/// both must give one status. A read by address, which the rail makes when
/// only a device's report knows the pull request, answers both, and so
/// does a lookup on another view.
#[test]
fn a_checkout_and_its_address_give_one_status() {
    let now = Instant::now();
    let mut peer = Peer::new();
    let url = "https://github.com/acme/api/pull/7";
    let view = View {
        origin: Origin::Ssh("studio".into()),
        login: "@host".into(),
    };
    let first = input("feature");
    peer.cache.report(
        &view,
        vec![(first.clone(), Some(reported(7, Tone::Ready)))],
        now,
    );
    let tones = |peer: &Peer| {
        (
            peer.cache.peek_input(&view, &first).map(|pr| pr.tone()),
            peer.cache.by_url(url).map(|pr| pr.tone()),
        )
    };
    assert_eq!(tones(&peer), (Some(Tone::Ready), Some(Tone::Ready)));

    // The rail reads GitHub itself: checks still run.
    let mut read = reported(7, Tone::Waiting);
    read.title = "Read".into();
    peer.cache
        .record_read(read, now, now + Duration::from_secs(5));
    assert_eq!(tones(&peer), (Some(Tone::Waiting), Some(Tone::Waiting)));

    // A newer report of it still open has no checks: the read keeps
    // answering both while it is fresh.
    peer.cache.report(
        &view,
        vec![(first.clone(), Some(reported(7, Tone::Ready)))],
        now + Duration::from_secs(8),
    );
    assert_eq!(tones(&peer), (Some(Tone::Waiting), Some(Tone::Waiting)));

    // A newer report that it merged answers both.
    peer.cache.report(
        &view,
        vec![(first.clone(), Some(reported(7, Tone::Merged)))],
        now + Duration::from_secs(10),
    );
    assert_eq!(tones(&peer), (Some(Tone::Merged), Some(Tone::Merged)));
}

/// Reads by address name no account, so signing out forgets them.
#[test]
fn signing_out_forgets_reads_by_address() {
    let now = Instant::now();
    let mut peer = Peer::new();
    let url = "https://github.com/acme/api/pull/7";
    peer.cache.record_read(reported(7, Tone::Waiting), now, now);
    assert!(peer.cache.by_url(url).is_some());
    peer.cache.clear();
    assert!(peer.cache.by_url(url).is_none());
}
