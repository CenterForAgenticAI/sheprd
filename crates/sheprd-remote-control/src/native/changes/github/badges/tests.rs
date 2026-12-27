use super::*;

fn reader(enabled: bool) -> Reader {
    Reader::new(enabled).standing_in(true)
}

#[test]
fn the_daemon_reads_badges_only_while_sheprd_is_away() {
    let start = Instant::now();
    let upkeep = Upkeep {
        started: start,
        ..Upkeep::default()
    };
    // Sheprd gets time to publish after the daemon starts.
    assert!(!upkeep.away(start));
    assert!(upkeep.away(start + AWAY));
    mark(&upkeep.published, start + AWAY);
    assert!(!upkeep.away(start + AWAY));
    assert!(upkeep.away(start + AWAY * 2));

    assert!(!reader(false).leads(), "Sheprd may still publish");
    assert!(reader(true).leads());
    let mut closed = reader(false);
    closed.upkeep.started = start - AWAY;
    assert!(closed.leads());
    closed.published();
    assert!(!closed.leads());
    // A demo's daemon never reads.
    let mut demo = Reader::new(false);
    demo.upkeep.started = start - AWAY;
    assert!(!demo.leads());
}

#[test]
fn badges_are_live_while_sheprd_or_the_daemon_keeps_them() {
    let now = Instant::now();
    let upkeep = Upkeep::default();
    assert!(!upkeep.live(false, now));
    mark(&upkeep.published, now);
    assert!(upkeep.live(false, now));
    // An enabled daemon ignores Sheprd's findings, so they vouch for none.
    assert!(!upkeep.live(true, now));
    assert!(!upkeep.live(false, now + AWAY));
    mark(&upkeep.read, now);
    assert!(upkeep.live(true, now));
    assert!(upkeep.live(false, now + AWAY));
    assert!(!upkeep.live(false, now + LIVE));
}

#[test]
fn standing_in_lends_phones_no_checks_or_logs() {
    use crate::control::changes::Wanted;
    let reader = reader(false);
    assert!(!reader.enabled());
    assert_eq!(
        reader.answer("/not/a/checkout", &Wanted::Checks),
        Err(Failure::GitHubSignIn)
    );
}

#[test]
fn new_checkouts_come_first_and_the_rest_wait_their_turn() {
    let now = Instant::now();
    let places: Vec<Place> = ["a", "b", "c"]
        .map(|id| (id.into(), format!("/{id}"), "main".into()))
        .into();
    let mut looked = HashMap::from([
        (places[0].clone(), now),
        (places[1].clone(), now + Duration::from_secs(1)),
    ]);
    assert_eq!(due(&places, &looked, REFRESH, now), Some(&places[2]));
    looked.insert(places[2].clone(), now + Duration::from_secs(2));
    assert_eq!(due(&places, &looked, REFRESH, now), None);
    assert_eq!(
        due(&places, &looked, REFRESH, now + REFRESH),
        Some(&places[0])
    );
}

#[test]
fn a_lookup_replaces_its_own_badge_and_a_failed_one_keeps_it() {
    let place: Place = ("w1".into(), "/src/api".into(), "fix".into());
    let mut badges = PullRequests {
        boot_id: "boot".into(),
        ..PullRequests::default()
    };
    record(&mut badges, &place, &Ok(Ok(None)));
    record(&mut badges, &place, &Ok(Ok(None)));
    assert_eq!(badges.absent.len(), 1);
    assert!(badges.valid() && badges.stands());
    record(&mut badges, &place, &Ok(Err(Failure::RateLimited)));
    assert_eq!(badges.absent.len(), 1);
    record(&mut badges, &place, &Ok(Err(Failure::GitHubSignIn)));
    assert!(badges.absent.is_empty() && !badges.stands());
}

#[test]
fn uncommitted_marks_follow_the_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path();
    assert_eq!(uncommitted(cwd), None, "no repository");
    super::super::super::local::git(cwd, &["init", "-b", "main"]).unwrap();
    assert_eq!(uncommitted(cwd), Some(false));
    std::fs::write(cwd.join("new"), "x").unwrap();
    assert_eq!(uncommitted(cwd), Some(true));

    let place: Place = ("w1".into(), "/src/api".into(), "fix".into());
    let mut badges = PullRequests::default();
    record_uncommitted(&mut badges, &place, true);
    record_uncommitted(&mut badges, &place, true);
    assert_eq!(badges.uncommitted.len(), 1);
    record_uncommitted(&mut badges, &place, false);
    assert!(badges.uncommitted.is_empty());
}
