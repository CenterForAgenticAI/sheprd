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

// The Git fixture is Unix-only.
#[cfg(unix)]
#[test]
fn a_run_started_by_hand_reviews_from_the_last_completed_review() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().canonicalize().unwrap().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| crate::testing::git(&repo, args);
    git(&["init", "-q", "-b", "main"]);
    for text in ["a", "b", "c"] {
        std::fs::write(repo.join("f"), text).unwrap();
        git(&["add", "f"]);
        git(&["commit", "-q", "-m", text]);
    }
    let at = |rev: &str| at(&repo, rev).unwrap().sha;
    let (first, last) = (at("HEAD~2"), at("HEAD"));
    let store = Store::open(&dir.path().join("a.db")).unwrap();
    let checkout = repo.to_string_lossy().into_owned();
    store
        .record_reviewed_commit("s", 0, &checkout, &first, 1)
        .unwrap();

    let mut space = SpaceValues {
        path: checkout.clone(),
        ..SpaceValues::default()
    };
    let kept = stamp_pass(&store, "s", 0, CommitEvent::Commit, None, &mut space);
    assert_eq!(kept.as_deref(), Some(checkout.as_str()));
    // B's changes are in range, not only C's.
    assert_eq!(
        (space.since.as_str(), space.head.as_str()),
        (first.as_str(), last.as_str())
    );
    assert_eq!(space.subject, "c");
}

/// The `local-review` sample's `sh` step, run as the runner runs it: the
/// snapshot holds the reviewed commit's files, never newer checkout edits.
#[cfg(unix)]
#[test]
fn the_local_review_sample_snapshots_the_reviewed_commit() {
    use sheprd_automation::{Limits, Source, Step, Values, Verdict};
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().canonicalize().unwrap().join("r");
    std::fs::create_dir_all(repo.join("d$(x)")).unwrap();
    let git = |args: &[&str]| crate::testing::git(&repo, args);
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a b.txt"), "one").unwrap();
    std::fs::write(repo.join("d$(x)/f"), "one").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "one"]);
    std::fs::write(repo.join("a b.txt"), "two").unwrap();
    // A submodule the commit adds has no files to export, and must not stop
    // the step: its change stays in the diff.
    let sub = dir.path().canonicalize().unwrap().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    crate::testing::git(&sub, &["init", "-q", "-b", "main"]);
    std::fs::write(sub.join("s"), "s").unwrap();
    crate::testing::git(&sub, &["add", "s"]);
    crate::testing::git(&sub, &["commit", "-q", "-m", "s"]);
    git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &sub.to_string_lossy(),
        "sm",
    ]);
    git(&["commit", "-q", "-am", "two"]);
    std::fs::write(repo.join("a b.txt"), "uncommitted").unwrap();
    let (since, head) = (
        at(&repo, "HEAD~1").unwrap().sha,
        at(&repo, "HEAD").unwrap().sha,
    );

    let sample = sheprd_automation::samples::find("local-review").unwrap();
    let mut first = None;
    Source::new("local-review", sample.source)
        .load(Limits::default())
        .unwrap()
        .run::<std::convert::Infallible>(0, |call| {
            first.get_or_insert_with(|| call.clone());
            Verdict::Succeeded
        })
        .unwrap();
    let space = SpaceValues {
        path: repo.to_string_lossy().into_owned(),
        head: head.clone(),
        since,
        ..SpaceValues::default()
    };
    let resolved = first.unwrap().resolve(&Values {
        space: Some(&space),
        ..Values::default()
    });
    let Step::Sh { command } = &resolved.call.step else {
        panic!("{:?}", resolved.call.step);
    };
    let output = sheprd_client::new_command("sh")
        .args(["-c", command])
        .envs(resolved.env.iter().map(|(k, v)| (k, v)))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let review = std::path::PathBuf::from(String::from_utf8(output.stdout).unwrap());
    let snapshot = review.join("snapshot");
    assert_eq!(
        std::fs::read_to_string(snapshot.join("a b.txt")).unwrap(),
        "two"
    );
    // Unchanged in the range: not exported.
    assert!(!snapshot.join("d$(x)/f").exists());
    let diff = std::fs::read_to_string(review.join("changes.diff")).unwrap();
    assert!(
        diff.contains("+two") && diff.contains("Subproject commit"),
        "{diff}"
    );
    assert!(!snapshot.join("sm").exists());
}
