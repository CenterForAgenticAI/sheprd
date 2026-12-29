use crate::nudge::{KEPT, Kind, LOOK_EVERY, Nudge, Reader, Target, coverage, publish};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn pull(number: u64) -> Nudge {
    Nudge::new("Org/App", Kind::PullRequest, Target::Pull(number)).unwrap()
}

#[test]
fn a_reader_gets_each_nudge_once_and_none_from_before_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().join("nudges");
    let now = Instant::now();
    let mut early = Reader::new(&dir);
    assert!(early.poll(now).is_empty());
    publish(&dir, [pull(1)], 1_000).unwrap();
    let mut late = Reader::new(&dir);
    assert!(late.poll(now).is_empty());
    // Not looked at again within the second.
    assert!(early.poll(now).is_empty());
    let now = now + LOOK_EVERY;
    let got = early.poll(now);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].nudge, pull(1));

    // Numbers grow even when the clock went back.
    publish(&dir, [pull(2), pull(3)], 5).unwrap();
    let now = now + LOOK_EVERY;
    for reader in [&mut early, &mut late] {
        let got = reader.poll(now);
        assert_eq!(
            got.iter().map(|sent| sent.seq).collect::<Vec<_>>(),
            [1_001, 1_002]
        );
        assert!(reader.poll(now + LOOK_EVERY).is_empty());
    }
    assert!(Reader::default().poll(now).is_empty());
}

#[test]
fn the_file_stays_small_private_and_survives_damage() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("nudges");
    publish(&dir, (1..=KEPT as u64 + 5).map(pull), 1).unwrap();
    let path = dir.join("journal.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("\"seq\"").count(), KEPT);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    std::fs::write(&path, "not json").unwrap();
    publish(&dir, [pull(9)], 2_000).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("2000"));
}

#[test]
fn a_nudge_says_what_it_is_about_and_refuses_odd_parts() {
    let url = "https://github.com/org/app/pull/7";
    let sha = "a".repeat(40);
    assert!(pull(7).about_pull(url, ""));
    assert!(!pull(8).about_pull(url, ""));
    assert!(!pull(7).about_pull("https://github.com/org/other/pull/7", ""));
    let head = Nudge::new("org/app", Kind::Checks, Target::Head(sha.clone())).unwrap();
    assert!(head.about_pull(url, &sha));
    assert!(!head.about_pull(url, &"b".repeat(40)));
    let opened = Nudge::new("org/app", Kind::PullRequest, Target::Branch("fix".into())).unwrap();
    assert!(opened.opened_from("fix", Some("Org/App"), None));
    assert!(opened.opened_from("fix", None, Some(url)));
    assert!(!opened.opened_from("main", Some("org/app"), None));
    // The same branch name in another repository, or in one not known yet.
    assert!(!opened.opened_from("fix", Some("org/other"), None));
    assert!(!opened.opened_from("fix", None, Some("https://github.com/x/y/pull/1")));
    assert!(!opened.opened_from("fix", None, None));

    for repo in ["app", "org/app/x", "org/a b", "/app"] {
        assert!(Nudge::new(repo, Kind::Review, Target::Pull(1)).is_none());
    }
    for target in [
        Target::Pull(0),
        Target::Head("abc".into()),
        Target::Branch("a\nb".into()),
        Target::Branch("x".repeat(256)),
    ] {
        assert!(Nudge::new("org/app", Kind::Review, target).is_none());
    }
}

#[test]
fn coverage_holds_only_while_it_is_kept_up() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join("nudges");
    let ms = |at: Duration| u64::try_from(at.as_millis()).unwrap();
    let clock = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let mut reader = Reader::new(&dir);
    let mut now = Instant::now();
    let mut look = |reader: &mut Reader| {
        now += LOOK_EVERY;
        reader.poll(now);
    };
    look(&mut reader);
    assert!(!reader.covers("org/app"), "nobody said so");

    coverage::publish(&dir, ["Org/App".to_owned()], ms(clock)).unwrap();
    look(&mut reader);
    assert!(reader.covers("org/APP"));
    assert!(reader.covers_pull("https://github.com/org/app/pull/7"));
    assert!(!reader.covers("org/other"));

    // Left behind by a daemon that stopped, or by a clock set back.
    for at in [clock - coverage::LASTS, clock + coverage::LASTS] {
        coverage::publish(&dir, ["org/app".to_owned()], ms(at)).unwrap();
        look(&mut reader);
        assert!(!reader.covers("org/app"));
    }
    coverage::publish(&dir, ["org/app".to_owned()], ms(clock)).unwrap();
    look(&mut reader);
    assert!(reader.covers("org/app"));
    std::fs::write(dir.join("coverage.json"), "not json").unwrap();
    look(&mut reader);
    assert!(!reader.covers("org/app"));
    assert!(!Reader::default().covers("org/app"));
}

#[test]
fn replacements_with_the_same_size_and_timestamp_are_seen() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let stamp = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let set_stamp = |name| {
        std::fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap()
            .set_modified(stamp)
            .unwrap();
    };
    let now = Instant::now();
    let ms = crate::github_calls::now_ms();
    let mut reader = Reader::new(dir);
    for (index, repo) in ["org/one", "org/two"].into_iter().enumerate() {
        coverage::publish(dir, [repo.to_owned()], ms).unwrap();
        set_stamp("coverage.json");
        // A full journal stays the same length as one entry replaces another.
        publish(dir, (1..=KEPT).map(|_| pull(1)), ms + index as u64 * 100).unwrap();
        set_stamp("journal.json");
        let got = reader.poll(now + LOOK_EVERY * index as u32);
        assert!(reader.covers(repo), "{repo}");
        assert_eq!(got.len(), index * KEPT);
    }
}
