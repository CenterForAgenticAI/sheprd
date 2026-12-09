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
