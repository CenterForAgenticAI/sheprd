use super::*;

const A: &str = "a41c9e2a41c9e2a41c9e2a41c9e2a41c9e2a41c9";
const B: &str = "9d10b4e9d10b4e9d10b4e9d10b4e9d10b4e9d10";

#[test]
fn parses_a_log_line() {
    let head = parse_log(&format!("{A}\0{B} 0123456\0fix: bound frame reads\n")).unwrap();
    assert_eq!(head.sha, A);
    assert_eq!(head.parent, B);
    assert_eq!(head.subject, "fix: bound frame reads");
}

#[test]
fn parses_a_root_commit_and_refuses_garbage() {
    let root = parse_log(&format!("{A}\0\0initial\n")).unwrap();
    assert_eq!(root.parent, "");
    assert!(parse_log("fatal: bad revision\n").is_none());
    assert!(parse_log("").is_none());
}

#[test]
fn the_first_look_never_fires() {
    let mut watch = Watch::default();
    assert_eq!(watch.observe("s", 0, "/w", A, None, 90, 0), Verdict::Wait);
    assert_eq!(
        watch.observe("s", 0, "/w", A, None, 90, 10_000),
        Verdict::Wait
    );
}

#[test]
fn a_new_commit_fires_once_after_the_debounce() {
    let mut watch = Watch::default();
    watch.observe("s", 0, "/w", A, None, 90, 0);
    assert_eq!(watch.observe("s", 0, "/w", B, None, 90, 100), Verdict::Wait);
    assert_eq!(watch.observe("s", 0, "/w", B, None, 90, 150), Verdict::Wait);
    assert_eq!(watch.observe("s", 0, "/w", B, None, 90, 190), Verdict::Fire);
    // Once the store records the firing, the same head stays quiet.
    assert_eq!(
        watch.observe("s", 0, "/w", B, Some(B), 90, 300),
        Verdict::Wait
    );
}

#[test]
fn a_burst_of_commits_restarts_the_wait() {
    let mut watch = Watch::default();
    watch.observe("s", 0, "/w", A, None, 90, 0);
    watch.observe("s", 0, "/w", B, None, 90, 100);
    assert_eq!(watch.observe("s", 0, "/w", A, None, 90, 180), Verdict::Wait);
    assert_eq!(watch.observe("s", 0, "/w", A, None, 90, 260), Verdict::Wait);
    assert_eq!(watch.observe("s", 0, "/w", A, None, 90, 270), Verdict::Fire);
}

#[test]
fn spaces_and_triggers_are_watched_apart() {
    let mut watch = Watch::default();
    watch.observe("s", 0, "/w", A, None, 90, 0);
    watch.observe("s", 1, "/w", A, None, 90, 0);
    watch.observe("s", 0, "/w", B, None, 90, 10);
    assert_eq!(watch.observe("s", 0, "/w", B, None, 90, 100), Verdict::Fire);
    assert_eq!(watch.observe("s", 1, "/w", A, None, 90, 100), Verdict::Wait);
    watch.retain(|_, index, _| index == 1);
    // Forgotten: the next look is a first look again.
    assert_eq!(watch.observe("s", 0, "/w", B, None, 90, 500), Verdict::Wait);
}

#[test]
fn a_commit_made_while_the_daemon_was_away_fires() {
    let mut watch = Watch::default();
    assert_eq!(
        watch.observe("s", 0, "/w", B, Some(A), 90, 0),
        Verdict::Wait
    );
    assert_eq!(
        watch.observe("s", 0, "/w", B, Some(A), 90, 90),
        Verdict::Fire
    );
}

#[test]
fn stamp_uses_the_settled_commit_and_refuses_anything_but_an_id() {
    let mut space = SpaceValues {
        path: "/nowhere".to_owned(),
        ..SpaceValues::default()
    };
    stamp(
        &mut space,
        &CommitRange {
            head: B.to_owned(),
            since: A.to_owned(),
        },
    );
    assert_eq!((space.head.as_str(), space.since.as_str()), (B, A));

    let mut space = SpaceValues::default();
    stamp(
        &mut space,
        &CommitRange {
            head: "--output=/tmp/x".to_owned(),
            since: String::new(),
        },
    );
    assert_eq!(space.head, "");
    assert!(is_sha(A) && !is_sha("HEAD") && !is_sha("abc"));
}
