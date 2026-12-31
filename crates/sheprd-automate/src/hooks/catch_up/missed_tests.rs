//! What a repository's own webhook asks GitHub to send again, minute by
//! minute, with a `gh` that answers from a file for each repository.

use super::*;
use std::{os::unix::fs::PermissionsExt as _, path::Path};

const NOW: i64 = 2_000_000_000;

fn sent(id: u64, guid: &str, event: &str, at: i64, status: u16) -> serde_json::Value {
    serde_json::json!({
        "id": id, "guid": guid, "event": event, "status_code": status,
        "delivered_at": jiff::Timestamp::from_second(at).unwrap().to_string(),
    })
}

/// A keeper with a webhook for each of `repos`, whose deliveries are in
/// `NAME.json` under `dir`; a repository without that file cannot be read.
fn keeper(dir: &Path, repos: &[&str]) -> Keeper {
    let paths = Paths::under(dir);
    std::fs::create_dir_all(&paths.state).unwrap();
    let gh = dir.join("gh");
    std::fs::write(
        &gh,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{0}/gh.log'\ncase \"$*\" in\n  *attempts*)\n    args=\"$*\"\n    id=${{args%/attempts}}\n    id=${{id##*/}}\n    test ! -e \"{0}/refuse-$id\" || {{ cat \"{0}/refuse-$id\" >&2; exit 1; }}\n    exit 0 ;;\n  *cursor=*)\n    args=\"$*\"\n    page=${{args##*cursor=}}\n    cat \"{0}/${{page%% *}}.json\"\n    exit $? ;;\nesac\nargs=\"$*\"\nname=${{args#*repos/o/}}\ncat \"{0}/${{name%%/*}}.json\"\n",
            dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let store = Store::open(&paths.database()).unwrap();
    for (id, repo) in (9..).zip(repos) {
        let slug = format!("o/{repo}");
        let row = store.repository_hook(&slug, NOW).unwrap();
        store
            .set_hook_github(&row.path, &row.name, Some((&slug, id)))
            .unwrap();
    }
    Keeper {
        log: Logbook::new(paths.log()),
        paths,
        gh: Some(gh),
        registry: Arc::default(),
        ranges: ranges::Shared::default(),
        stop: Arc::default(),
    }
}

fn list(dir: &Path, repo: &str, sent: &[serde_json::Value]) {
    let list = serde_json::Value::from(sent.to_vec()).to_string();
    std::fs::write(dir.join(format!("{repo}.json")), list).unwrap();
}

/// Page `name` with only `one` on it, before the page `next`.
fn page(dir: &Path, name: &str, one: serde_json::Value, next: &str) {
    let page = format!(
        "HTTP/2.0 200 OK\r\nLink: <https://api.github.com/x?cursor={next}>; rel=\"next\"\r\n\r\n[{one}]"
    );
    std::fs::write(dir.join(format!("{name}.json")), page).unwrap();
}

/// The calls to `gh` that contain `what`.
fn calls(dir: &Path, what: &str) -> Vec<String> {
    let log = std::fs::read_to_string(dir.join("gh.log")).unwrap();
    log.lines()
        .filter(|line| line.contains(what))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_repository_asks_at_once_for_the_comments_it_missed_and_not_for_checks() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["r"]);
    list(
        dir.path(),
        "r",
        &[
            sent(18, "again", "issue_comment", NOW - 20, 202),
            sent(17, "check", "check_run", NOW - 30, 503),
            sent(16, "comment", "issue_comment", NOW - 40, 503),
            sent(15, "came", "issue_comment", NOW - 50, 202),
            sent(14, "again", "issue_comment", NOW - 60, 503),
            sent(13, "review", "pull_request_review", NOW - 70, 502),
            sent(12, "old", "issue_comment", NOW - MISSED_SECONDS - 1, 503),
        ],
    );
    let mut missed = Missed::default();
    keeper.fetch_missed(&mut missed, Pace::default(), NOW);
    // Too soon for the resends to have come.
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + RESEND_SECONDS - 1);
    assert_eq!(
        calls(dir.path(), "attempts"),
        [
            "api --method POST repos/o/r/hooks/9/deliveries/13/attempts",
            "api --method POST repos/o/r/hooks/9/deliveries/16/attempts",
        ]
    );
    // The log counts the checks too.
    let said = std::fs::read_to_string(keeper.paths.log()).unwrap();
    assert!(said.contains("4 of 6 deliveries lost (502: 1, 503: 3) in 3 minutes"));
}

#[test]
fn a_resend_that_is_lost_too_is_asked_for_again_but_not_forever() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["r"]);
    let mut missed = Missed::default();
    let mut attempts = vec![sent(20, "comment", "issue_comment", NOW - 10, 503)];
    for minute in 0..8 {
        let now = NOW + minute * 60;
        list(dir.path(), "r", &attempts);
        let before = calls_or_none(dir.path());
        keeper.fetch_missed(&mut missed, Pace::default(), now);
        if calls(dir.path(), "attempts").len() > before {
            // The relay refuses that one as well.
            let id = 21 + u64::try_from(minute).unwrap();
            attempts.insert(0, sent(id, "comment", "issue_comment", now + 1, 503));
        }
    }
    assert_eq!(
        calls(dir.path(), "attempts"),
        [20, 21, 22]
            .map(|id| format!("api --method POST repos/o/r/hooks/9/deliveries/{id}/attempts"))
    );
}

fn calls_or_none(dir: &Path) -> usize {
    if dir.join("gh.log").exists() {
        calls(dir, "attempts").len()
    } else {
        0
    }
}

#[test]
fn a_repository_that_cannot_be_read_holds_up_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["bad", "good"]);
    list(dir.path(), "good", &[]);
    let mut missed = Missed::default();
    for minute in 0..6 {
        keeper.fetch_missed(&mut missed, Pace::default(), NOW + minute * 60);
    }
    assert_eq!(calls(dir.path(), "repos/o/good/").len(), 6);
    // At once, then after one minute and two more.
    assert_eq!(calls(dir.path(), "repos/o/bad/").len(), 3);
}

/// A `gh` that fails says `why`.
fn refuse(dir: &Path, id: u64, why: &str) {
    std::fs::write(dir.join(format!("refuse-{id}")), why).unwrap();
}

#[test]
fn a_look_after_failed_ones_goes_back_to_the_last_that_went_through() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["r"]);
    let mut missed = Missed::default();
    // Reads fail until each wait is far longer than a usual look goes back.
    for minute in 0..33 {
        keeper.fetch_missed(&mut missed, Pace::default(), NOW + minute * 60);
    }
    let lost = NOW + 32 * 60;
    list(
        dir.path(),
        "r",
        &[sent(16, "comment", "issue_comment", lost, 503)],
    );
    for minute in 33..70 {
        keeper.fetch_missed(&mut missed, Pace::default(), NOW + minute * 60);
    }
    assert_eq!(calls(dir.path(), "deliveries/16/attempts").len(), 1);
    // Back to usual: not an hour each time.
    let read = missed.hooks.values().next().unwrap().read;
    assert_eq!(read, NOW + 69 * 60);
    assert_eq!(Look::since(read, read + 60).back, MISSED_SECONDS);
    assert_eq!(Look::since(read, read + 86_400).back, MISSED_LONGEST);
}

#[test]
fn a_delivery_github_will_not_resend_holds_up_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["r"]);
    list(
        dir.path(),
        "r",
        &[
            sent(16, "newer", "issue_comment", NOW - 10, 503),
            sent(15, "never", "issue_comment", NOW - 20, 503),
        ],
    );
    refuse(dir.path(), 15, "gh: Not Found (HTTP 404)");
    let mut missed = Missed::default();
    keeper.fetch_missed(&mut missed, Pace::default(), NOW);
    assert_eq!(calls(dir.path(), "deliveries/16/attempts").len(), 1);
    let said = std::fs::read_to_string(keeper.paths.log()).unwrap();
    assert!(
        said.contains("asked GitHub for 1 missed deliveries"),
        "{said}"
    );
    // The refused one is tried again, but not forever.
    for minute in 1..6 {
        keeper.fetch_missed(&mut missed, Pace::default(), NOW + minute * 60);
    }
    assert_eq!(calls(dir.path(), "deliveries/15/attempts").len(), 3);
}

#[test]
fn nothing_is_asked_for_while_github_refuses_the_account() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["a", "b"]);
    for (repo, id) in [("a", 15), ("b", 25)] {
        list(
            dir.path(),
            repo,
            &[
                sent(id + 1, "newer", "issue_comment", NOW - 10, 503),
                sent(id, "older", "issue_comment", NOW - 20, 503),
            ],
        );
        refuse(dir.path(), id, "gh: API rate limit exceeded (HTTP 403)");
    }
    let mut missed = Missed::default();
    // Another program was refused.
    let refused = Pace {
        refused: Some(Duration::from_secs(60)),
        ..Pace::default()
    };
    keeper.fetch_missed(&mut missed, refused, NOW);
    assert!(!dir.path().join("gh.log").exists());
    // This one is: neither the next delivery nor the next repository goes.
    keeper.fetch_missed(&mut missed, Pace::default(), NOW);
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + 59);
    assert_eq!(calls(dir.path(), "api").len(), 2);
    // Once it is over, all of them do.
    std::fs::remove_file(dir.path().join("refuse-15")).unwrap();
    std::fs::remove_file(dir.path().join("refuse-25")).unwrap();
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + 60);
    assert_eq!(calls(dir.path(), "attempts").len(), 1 + 4);
}

#[test]
fn each_loss_is_logged_once_and_a_partial_count_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["r"]);
    let mut missed = Missed::default();
    let first = sent(1, "check", "check_run", NOW - 5, 503);
    list(dir.path(), "r", std::slice::from_ref(&first));
    keeper.fetch_missed(&mut missed, Pace::default(), NOW);
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + 60);
    let second = sent(2, "check-2", "check_run", NOW + 70, 502);
    list(dir.path(), "r", &[second, first]);
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + 120);
    let said = std::fs::read_to_string(keeper.paths.log()).unwrap();
    assert_eq!(said.matches("deliveries lost").count(), 2, "{said}");
    assert!(said.contains("1 of 1 deliveries lost (502: 1) in 2 minutes"));

    let mut tally = Tally::after(NOW - 60);
    tally.lost.insert(503, 2);
    tally.all = 3;
    assert_eq!(
        tally.said(NOW).unwrap(),
        "2 of 3 deliveries lost (503: 2) in 1 minutes; not all were read"
    );
}

#[test]
fn a_loss_on_a_page_that_failed_is_counted_once_it_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["r"]);
    let newer = sent(2, "newer", "check_run", NOW - 5, 503);
    page(dir.path(), "r", newer, "older");
    let mut missed = Missed::default();
    keeper.fetch_missed(&mut missed, Pace::default(), NOW);
    list(
        dir.path(),
        "older",
        &[sent(1, "older", "check_run", NOW - 30, 502)],
    );
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + 60);
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + 120);
    let said = std::fs::read_to_string(keeper.paths.log()).unwrap();
    assert!(said.contains("1 of 1 deliveries lost (503: 1) in 3 minutes; not all were read"));
    assert!(said.contains("2 of 2 deliveries lost (502: 1, 503: 1) in 3 minutes"));
    assert_eq!(said.matches("deliveries lost").count(), 2, "{said}");
}

#[test]
fn a_comment_behind_many_pages_of_checks_is_asked_for_and_reading_ends() {
    let dir = tempfile::tempdir().unwrap();
    let keeper = keeper(dir.path(), &["r"]);
    let check = |id: u64| sent(id, &format!("check-{id}"), "check_run", NOW - 5, 202);
    page(dir.path(), "r", check(1), "p2");
    for id in 2..8 {
        page(
            dir.path(),
            &format!("p{id}"),
            check(id),
            &format!("p{}", id + 1),
        );
    }
    list(
        dir.path(),
        "p8",
        &[sent(8, "comment", "issue_comment", NOW - 30, 503)],
    );
    let mut missed = Missed::default();
    keeper.fetch_missed(&mut missed, Pace::default(), NOW);
    assert_eq!(calls(dir.path(), "deliveries/8/attempts").len(), 1);

    // Pages without end: read up to the limit, and no further back next time.
    std::fs::remove_file(dir.path().join("gh.log")).unwrap();
    page(dir.path(), "p8", check(9), "p8");
    keeper.fetch_missed(&mut missed, Pace::default(), NOW + 60);
    assert_eq!(calls(dir.path(), "deliveries?").len(), MISSED_PAGES);
    assert_eq!(missed.hooks.values().next().unwrap().read, NOW + 60);
}
