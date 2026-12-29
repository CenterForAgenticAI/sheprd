#![allow(clippy::unwrap_used)]

use super::{Outcome, parse, url_encode};
use crate::Server;
use serde_json::json;

const OID: &str = "0123456789abcdef0123456789abcdef01234567";

fn response(nodes: serde_json::Value) -> serde_json::Value {
    json!({"data": {"repository": {"defaultBranchRef": {"name": "main", "target": {
        "oid": OID,
        "url": format!("https://github.com/acme/app/commit/{OID}"),
        "messageHeadline": "Merge pull request #7\u{202e}",
        "committedDate": "2026-12-09T10:00:00Z",
        "statusCheckRollup": {"contexts": {"pageInfo": {"hasNextPage": false}, "nodes": nodes}}
    }}}}})
}

#[test]
fn running_check_makes_the_run_pending() {
    let checks = parse(
        &response(json!([
            {"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "SUCCESS",
             "detailsUrl": "https://github.com/acme/app/actions/runs/1/job/2"},
            {"__typename": "CheckRun", "name": "test", "status": "IN_PROGRESS", "conclusion": null},
        ])),
        &Server::GitHub,
        "acme",
        "app",
    )
    .unwrap()
    .unwrap();
    assert_eq!(checks.branch, "main");
    assert_eq!(checks.short_oid(), "0123456");
    assert_eq!(checks.counts(), [1, 0, 1, 0]);
    assert_eq!(checks.outcome(), Some(Outcome::Pending));
    assert!(!checks.headline.contains('\u{202e}'));
    assert_eq!(
        checks.runs_url,
        "https://github.com/acme/app/actions?query=branch%3Amain"
    );
}

#[test]
fn failure_wins_and_unsafe_links_drop() {
    let checks = parse(
        &response(json!([
            {"__typename": "CheckRun", "name": "lint", "status": "COMPLETED", "conclusion": "FAILURE",
             "detailsUrl": "javascript:alert(1)"},
            {"__typename": "StatusContext", "context": "deploy", "state": "SUCCESS"},
        ])),
        &Server::GitHub,
        "acme",
        "app",
    )
    .unwrap()
    .unwrap();
    assert_eq!(checks.outcome(), Some(Outcome::Failed));
    let lint = checks.checks().next().unwrap();
    assert_eq!((lint.name, lint.url), ("lint", None));
}

#[test]
fn no_checks_and_no_branch() {
    let checks = parse(&response(json!([])), &Server::GitHub, "acme", "app")
        .unwrap()
        .unwrap();
    assert_eq!(checks.outcome(), None);
    let empty = json!({"data": {"repository": {"defaultBranchRef": null}}});
    assert!(
        parse(&empty, &Server::GitHub, "acme", "app")
            .unwrap()
            .is_none()
    );
    let missing = json!({"data": {"repository": null}});
    assert!(parse(&missing, &Server::GitHub, "acme", "app").is_err());
}

#[test]
fn foreign_commit_url_is_replaced() {
    let mut value = response(json!([]));
    value["data"]["repository"]["defaultBranchRef"]["target"]["url"] =
        json!("https://evil.example/x");
    let checks = parse(&value, &Server::GitHub, "acme", "app")
        .unwrap()
        .unwrap();
    assert_eq!(
        checks.url,
        format!("https://github.com/acme/app/commit/{OID}")
    );
}

#[test]
fn encodes_query_values() {
    assert_eq!(url_encode("branch:release/1 x"), "branch%3Arelease%2F1%20x");
}

#[test]
fn an_incomplete_list_takes_github_s_verdict() {
    let mut value = response(json!([
        {"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "SUCCESS"},
    ]));
    let rollup =
        &mut value["data"]["repository"]["defaultBranchRef"]["target"]["statusCheckRollup"];
    rollup["contexts"]["pageInfo"]["hasNextPage"] = json!(true);
    rollup["state"] = json!("FAILURE");
    let checks = parse(&value, &Server::GitHub, "acme", "app")
        .unwrap()
        .unwrap();
    assert!(checks.truncated);
    assert_eq!(checks.outcome(), Some(Outcome::Failed));
    // A required check not reported yet keeps the run going.
    value["data"]["repository"]["defaultBranchRef"]["target"]["statusCheckRollup"]["state"] =
        json!("EXPECTED");
    let checks = parse(&value, &Server::GitHub, "acme", "app")
        .unwrap()
        .unwrap();
    assert_eq!(checks.outcome(), Some(Outcome::Pending));
    assert!(checks.running());
}

#[test]
fn a_failure_beside_a_running_check_still_runs() {
    let checks = parse(
        &response(json!([
            {"__typename": "CheckRun", "name": "lint", "status": "COMPLETED", "conclusion": "FAILURE"},
            {"__typename": "CheckRun", "name": "test", "status": "IN_PROGRESS"},
        ])),
        &Server::GitHub,
        "acme",
        "app",
    )
    .unwrap()
    .unwrap();
    assert_eq!(checks.outcome(), Some(Outcome::Failed));
    assert!(checks.running());
}

#[test]
fn only_a_status_or_something_unlisted_may_end_without_a_nudge() {
    let checks = |nodes: serde_json::Value, state: &str| {
        let answer = serde_json::json!({"data": {"repository": {"defaultBranchRef": {
            "name": "main", "target": {"oid": "a".repeat(40), "messageHeadline": "x",
            "committedDate": "2026-12-09T10:00:00Z",
            "statusCheckRollup": {"state": state, "contexts": {"nodes": nodes}}}}}}});
        parse(&answer, &Server::GitHub, "acme", "app")
            .unwrap()
            .unwrap()
    };
    let run =
        serde_json::json!({"__typename": "CheckRun", "name": "test", "status": "IN_PROGRESS"});
    let status =
        serde_json::json!({"__typename": "StatusContext", "context": "ci", "state": "PENDING"});
    assert!(!checks(serde_json::json!([run]), "PENDING").awaits_status());
    assert!(checks(serde_json::json!([run, status]), "PENDING").awaits_status());
    assert!(checks(serde_json::json!([]), "PENDING").awaits_status());
    assert!(!checks(serde_json::json!([]), "SUCCESS").awaits_status());
}
