use crate::github_calls::*;
use serde_json::json;
use std::time::{Duration, Instant};

const NOW: u64 = 1_800_000_000_000;
const MINUTE: u64 = 60_000;

fn call(account: &str, remaining: u64, reset_ms: u64) -> Call {
    Call {
        at_ms: NOW,
        program: "app".into(),
        source: "pull_request".into(),
        account: Some(account.into()),
        resource: GRAPHQL.into(),
        cost: Some(3),
        left: Some(Left {
            limit: 5000,
            remaining,
            used: 5000 - remaining,
            reset_ms,
        }),
        ..Call::default()
    }
}

fn followed(dir: &Path, calls: &[Call]) -> Log {
    for call in calls {
        append(dir, call).unwrap();
    }
    let mut log = Log::new(dir);
    assert!(log.poll(Instant::now(), || Some("here".into())));
    log
}

fn budget(dir: &Path, calls: &[Call]) -> Budget {
    followed(dir, calls).budget
}

#[test]
fn github_times_are_read_as_unix_milliseconds() {
    assert_eq!(unix_ms("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(unix_ms("2024-02-29T12:30:05Z"), Some(1_709_209_805_000));
    assert_eq!(unix_ms("2026-12-28T18:30:00Z"), Some(1_798_482_600_000));
    for bad in [
        "",
        "2026-12-28",
        "2026-13-28T18:30:00Z",
        "2026-12-28T25:30:00Z",
    ] {
        assert_eq!(unix_ms(bad), None, "{bad}");
    }
}

#[test]
fn a_metered_query_asks_its_cost_and_the_reader_never_sees_it() {
    let query = with_budget(
        "query($n: Int!, $k: [ID!] = []) {\n  repository { id }\n}\nfragment F on X { y }",
    );
    assert!(query.starts_with("query($n: Int!, $k: [ID!] = []) { sheprdBudget: rateLimit"));
    assert!(query.ends_with("fragment F on X { y }"));
    let mutation = "mutation($id: ID!) { merge(id: $id) { x } }";
    assert_eq!(with_budget(mutation), mutation);
    let mut answer = json!({"data": {
        "sheprdBudget": {"cost": 2, "limit": 5000, "remaining": 10, "used": 4990,
            "resetAt": "2026-12-28T18:30:00Z"},
        "sheprdAccount": {"login": "Mona"},
        "repository": {"id": 1}
    }});
    let call = metering(&mut answer).unwrap();
    assert_eq!(answer, json!({"data": {"repository": {"id": 1}}}));
    assert_eq!(call.account.as_deref(), Some("mona"));
    assert_eq!(call.cost, Some(2));
    assert_eq!(call.left.unwrap().reset_ms, 1_798_482_600_000);
    assert_eq!(metering(&mut json!({"data": {"sheprdBudget": null}})), None);
}

#[test]
fn timers_slow_down_only_when_what_is_left_would_not_last() {
    let dir = tempfile::tempdir().unwrap();
    let budget = budget(
        dir.path(),
        &[
            call("plenty", 3000, NOW + 59 * MINUTE),
            call("low", 500, NOW + 30 * MINUTE),
            call("refills", 500, NOW + 2 * MINUTE),
        ],
    );
    let stretch = |login| budget.pace(Some(login), NOW).stretch;
    assert_eq!(stretch("plenty"), 1.0);
    assert_eq!(
        stretch("Low"),
        5.0,
        "half the hour on a tenth of the points"
    );
    assert_eq!(stretch("refills"), 1.0);
    assert_eq!(stretch("unknown"), 1.0);
    let wait = Duration::from_secs(60);
    assert_eq!(budget.pace(Some("low"), NOW).apply(wait), wait * 5);
}

#[test]
fn a_spent_counter_holds_though_another_has_points_left() {
    let dir = tempfile::tempdir().unwrap();
    let spent = call("mona", 0, NOW + 20 * MINUTE);
    let budget = budget(dir.path(), &[spent, call("mona", 3178, NOW + 24 * MINUTE)]);
    let pace = budget.pace(Some("mona"), NOW);
    assert_eq!(pace.refused, Some(Duration::from_millis(20 * MINUTE)));
    assert_eq!(budget.tightest("mona", NOW).unwrap().left.remaining, 0);
    let later = NOW + 21 * MINUTE;
    assert_eq!(budget.pace(Some("mona"), later).refused, None);
    assert_eq!(budget.tightest("mona", later).unwrap().left.remaining, 3178);
}

#[test]
fn gh_refusals_follow_the_callers_sign_in_across_interleaved_calls() {
    let dir = tempfile::tempdir().unwrap();
    let asked = |identity: &str, login, remaining| Call {
        gh: true,
        gh_identity: Some(identity.into()),
        ..call(login, remaining, NOW + 30 * MINUTE)
    };
    let refused = |identity: Option<String>| Call {
        at_ms: NOW,
        gh: true,
        gh_identity: identity,
        resource: GRAPHQL.into(),
        refused: is_refusal("gh: API rate limit already exceeded for user ID 1."),
        ..Call::default()
    };
    let here = String::from("here");
    let calls = [
        asked(&here, "mona", 4000),
        asked("other", "octo", 0),
        refused(None),
        refused(Some("unknown".into())),
    ];
    let mut log = followed(dir.path(), &calls);
    assert_eq!(log.budget.pace(None, NOW), Pace::default());
    assert_eq!(
        log.budget.pace(Some("octo"), NOW).refused,
        Some(Duration::from_secs(1800))
    );
    append(dir.path(), &refused(Some(here))).unwrap();
    assert!(log.poll(Instant::now() + budget::LOOK_EVERY, || Some("here".into())));
    assert_eq!(
        log.budget.pace(None, NOW).refused,
        Some(Duration::from_secs(300))
    );
    assert_eq!(
        log.budget.pace(None, NOW),
        log.budget.pace(Some("mona"), NOW)
    );
    // A sign-in change takes effect even if nobody appended a call.
    assert!(log.poll(Instant::now() + budget::LOOK_EVERY * 2, || Some(
        "other".into()
    )));
    assert_eq!(
        log.budget.pace(None, NOW),
        log.budget.pace(Some("octo"), NOW)
    );
}

#[test]
fn a_reader_follows_the_log_past_a_half_written_line_and_a_new_log() {
    let dir = tempfile::tempdir().unwrap();
    let mut log = followed(dir.path(), &[call("mona", 4000, NOW + 30 * MINUTE)]);
    let remaining = |log: &Log| log.budget.tightest("mona", NOW).unwrap().left.remaining;
    let look = |log: &mut Log| {
        log.poll(Instant::now() + Duration::from_secs(60), || None);
    };
    let mut line = serde_json::to_vec(&call("mona", 3000, NOW + 30 * MINUTE)).unwrap();
    line.push(b'\n');
    let path = dir.path().join(FILE);
    let (first, rest) = line.split_at(40);
    let write = |bytes: &[u8]| {
        crate::private::open_append(&path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    };
    write(first);
    look(&mut log);
    assert_eq!(remaining(&log), 4000);
    write(rest);
    log.poll(Instant::now() + Duration::from_secs(120), || None);
    assert_eq!(remaining(&log), 3000);
    fs::remove_file(&path).unwrap();
    append(dir.path(), &call("mona", 2000, NOW + 30 * MINUTE)).unwrap();
    log.poll(Instant::now() + Duration::from_secs(180), || None);
    assert_eq!(remaining(&log), 2000);
}

#[test]
fn rotation_keeps_refusals_at_the_start_of_an_equal_or_longer_log() {
    for longer in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut log = followed(dir.path(), &[call("mona", 0, NOW + MINUTE)]);
        let old_len = fs::metadata(&path).unwrap().len();
        fs::rename(&path, dir.path().join(OLDER)).unwrap();
        append(dir.path(), &call("octo", 0, NOW + MINUTE)).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), old_len);
        if longer {
            append(dir.path(), &call("another", 3000, NOW + MINUTE)).unwrap();
        }
        let now = Instant::now() + budget::LOOK_EVERY;
        assert!(log.poll(now, || None));
        assert!(log.budget.pace(Some("octo"), NOW).refused.is_some());
        assert!(log.budget.pace(Some("mona"), NOW).refused.is_some());
        assert!(!log.poll(now + budget::LOOK_EVERY, || None));
    }
}

#[test]
fn totals_add_up_each_feature_since_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut old = call("mona", 4000, NOW);
    old.at_ms = NOW - 1;
    let mut watch = call("mona", 4000, NOW);
    watch.source = "watch".into();
    watch.cost = Some(10);
    watch.refused = true;
    for call in [
        &old,
        &call("mona", 4000, NOW),
        &call("mona", 4000, NOW),
        &watch,
    ] {
        append(dir.path(), call).unwrap();
    }
    let totals = totals(dir.path(), NOW).unwrap();
    let seen: Vec<_> = totals
        .iter()
        .map(|t| (t.source.as_str(), t.calls, t.points, t.refused))
        .collect();
    assert_eq!(seen, [("watch", 1, 10, 1), ("pull_request", 2, 6, 0)]);
}

#[test]
fn the_same_login_on_an_enterprise_server_is_another_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut refused = call("mona@git.example.com", 0, NOW + 20 * MINUTE);
    refused.refused = true;
    let budget = budget(
        dir.path(),
        &[call("mona", 4000, NOW + 30 * MINUTE), refused],
    );
    assert_eq!(budget.pace(Some("mona"), NOW), Pace::default());
    assert!(
        budget
            .pace(Some("Mona@git.example.com"), NOW)
            .refused
            .is_some()
    );
}

#[test]
fn gh_qualifies_enterprise_logins_and_discards_the_viewer_url() {
    let logged = |url: Option<&str>, host| {
        let mut answer = json!({"data":{
            "sheprdAccount":{"login":"Mona", "url":url},
            "sheprdBudget":{"cost":1}
        }});
        let call = gh_call("watch", &mut answer, host);
        assert_eq!(answer, json!({"data":{}}));
        call.account
    };
    assert_eq!(
        logged(Some("https://github.com/Mona"), None).as_deref(),
        Some("mona")
    );
    assert_eq!(
        logged(Some("https://Git.Example:443/Mona"), None).as_deref(),
        Some("mona@git.example")
    );
    assert_eq!(
        logged(None, Some("Git.Example:8443")).as_deref(),
        Some("mona@git.example:8443")
    );
    assert_eq!(logged(None, Some("bad@host/path")), None);
    let mut unlimited = json!({"data":{
        "sheprdAccount":{"login":"Mona","url":"https://git.example/Mona"},
        "sheprdBudget":null
    }});
    let call = gh_call("watch", &mut unlimited, None);
    assert_eq!(call.account.as_deref(), Some("mona@git.example"));
    assert_eq!(call.left, None);
    assert_eq!(unlimited, json!({"data":{}}));
}

#[test]
fn gh_rest_refusals_are_counted_without_stopping_graphql() {
    let dir = tempfile::tempdir().unwrap();
    let mut refused = gh_rest("run view", Some("gh: API rate limit exceeded"));
    refused.at_ms = NOW;
    refused.account = Some("mona".into());
    let budget = budget(dir.path(), &[refused]);
    assert_eq!(budget.pace(Some("mona"), NOW), Pace::default());
    let total = totals(dir.path(), NOW).unwrap();
    assert_eq!(total[0].resource, "core");
    assert_eq!((total[0].calls, total[0].refused), (1, 1));
    assert!(!gh_rest("run view", None).refused);
    assert!(!gh_rest("run view", Some("not found")).refused);
}
