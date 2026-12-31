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
            "#!/bin/sh\necho \"$*\" >> '{0}/gh.log'\ncase \"$*\" in *attempts*) exit 0 ;; esac\nargs=\"$*\"\nname=${{args#*repos/o/}}\ncat \"{0}/${{name%%/*}}.json\"\n",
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
    let mut misses = HashMap::new();
    keeper.fetch_missed(&mut misses, NOW);
    // Too soon for the resends to have come.
    keeper.fetch_missed(&mut misses, NOW + RESEND_SECONDS - 1);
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
    let mut misses = HashMap::new();
    let mut attempts = vec![sent(20, "comment", "issue_comment", NOW - 10, 503)];
    for minute in 0..8 {
        let now = NOW + minute * 60;
        list(dir.path(), "r", &attempts);
        let before = calls_or_none(dir.path());
        keeper.fetch_missed(&mut misses, now);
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
    let mut misses = HashMap::new();
    for minute in 0..6 {
        keeper.fetch_missed(&mut misses, NOW + minute * 60);
    }
    assert_eq!(calls(dir.path(), "repos/o/good/").len(), 6);
    // At once, then after one minute and two more.
    assert_eq!(calls(dir.path(), "repos/o/bad/").len(), 3);
}
