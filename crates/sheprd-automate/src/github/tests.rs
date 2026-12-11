use super::*;
use serde_json::json;
use sheprd_automation::PrCondition;

#[test]
fn parses_github_remote_urls() {
    assert_eq!(
        parse_github_slug("https://github.com/org/sheprd.git"),
        Some(("org".into(), "sheprd".into()))
    );
    assert_eq!(
        parse_github_slug("git@github.com:org/sheprd.git"),
        Some(("org".into(), "sheprd".into()))
    );
    assert_eq!(
        parse_github_slug("ssh://git@github.com/org/sheprd"),
        Some(("org".into(), "sheprd".into()))
    );
    assert_eq!(parse_github_slug("https://gitlab.com/org/sheprd.git"), None);
}

#[test]
fn parses_greptile_scores_and_rejects_impersonators() {
    assert_eq!(
        parse_greptile_score("<h3>Confidence Score: 4/5</h3>\nSome notes."),
        Some(4)
    );
    assert_eq!(
        parse_greptile_score("Greptile review: 5/5 - looks great!"),
        Some(5)
    );
    assert_eq!(parse_greptile_score("Not a score: 14/5 or 3/50"), None);

    let payload = json!({
        "data": {
            "repository": {
                "pullRequests": {
                    "pageInfo": { "hasNextPage": true, "endCursor": "cursor-2" },
                    "nodes": [
                        {
                            "number": 10,
                            "title": "Needs work",
                            "url": "https://github.com/org/app/pull/10",
                            "headRefName": "feat/a",
                            "headRefOid": "abc123",
                            "isCrossRepository": false,
                            "headRepositoryOwner": { "login": "org" },
                            "baseRepository": { "owner": { "login": "org" } },
                            "reviewDecision": "REVIEW_REQUIRED",
                            "mergeStateStatus": "CLEAN",
                            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": [
                                { "__typename": "CheckRun", "name": "ci / test", "status": "COMPLETED", "conclusion": "FAILURE" }
                            ] } } } }] },
                            "comments": { "nodes": [
                                { "id": "c1", "updatedAt": "2026-10-01T10:00:00Z", "body": "Confidence Score: 3/5", "author": { "__typename": "Bot", "login": "greptile-apps" } },
                                // Regular users cannot spoof Greptile to suppress a real 3/5 review.
                                { "id": "c_spoof_1", "updatedAt": "2026-10-01T12:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "User", "login": "greptile-fan" } },
                                { "id": "c_spoof_2", "updatedAt": "2026-10-01T13:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "User", "login": "greptile-apps" } },
                                { "id": "c_spoof_3", "updatedAt": "2026-10-01T14:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "Bot", "login": "greptile-helper" } }
                            ] },
                            "reviews": { "nodes": [] }
                        },
                        {
                            "number": 11,
                            "title": "Already 5/5",
                            "url": "https://github.com/org/app/pull/11",
                            "headRefName": "feat/b",
                            "headRefOid": "def456",
                            "reviewDecision": "APPROVED",
                            "mergeStateStatus": "CLEAN",
                            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": [] } } } }] },
                            "comments": { "nodes": [
                                { "id": "c2", "updatedAt": "2026-10-01T10:00:00Z", "body": "Confidence Score: 3/5", "author": { "__typename": "Bot", "login": "greptile-apps" } },
                                { "id": "c3", "updatedAt": "2026-10-01T11:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "Bot", "login": "greptile-apps" } }
                            ] },
                            "reviews": { "nodes": [] }
                        }
                    ]
                }
            }
        }
    });
    let (prs, cursor) = parse_open_prs_page(&payload);
    assert_eq!(cursor.as_deref(), Some("cursor-2"));
    assert_eq!(prs.len(), 2);
    assert_eq!(prs[0].greptile.as_ref().map(|g| g.score), Some(3));
    assert!(matches_pr_condition(&prs[0], PrCondition::GreptileBelow5).is_some());
    assert!(matches_pr_condition(&prs[0], PrCondition::CiFailed).is_some());
    assert_eq!(prs[0].failed_checks, vec!["ci / test"]);
    assert!(prs[0].is_same_repository());
    // Missing repository fields fail closed as a fork.
    assert!(prs[1].cross_repository);
    assert!(!prs[1].is_same_repository());

    assert_eq!(prs[1].greptile.as_ref().map(|g| g.score), Some(5));
    assert!(matches_pr_condition(&prs[1], PrCondition::GreptileBelow5).is_none());
    assert!(matches_pr_condition(&prs[1], PrCondition::CiFailed).is_none());
}

#[test]
fn running_checks_are_pending_and_greptile_s_own_check_holds_its_score() {
    let payload = json!({ "data": { "repository": { "pullRequests": {
        "pageInfo": { "hasNextPage": false, "endCursor": null },
        "nodes": [{
            "number": 12, "title": "Running", "url": "https://github.com/org/app/pull/12",
            "headRefName": "feat/c", "headRefOid": "aaa",
            "mergeStateStatus": "UNKNOWN",
            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": [
                { "__typename": "CheckRun", "name": "ci / test", "status": "IN_PROGRESS", "conclusion": null },
                { "__typename": "CheckRun", "name": "Greptile Review", "status": "QUEUED", "conclusion": null,
                  "checkSuite": { "app": { "slug": "greptile-apps" } } },
                { "__typename": "StatusContext", "context": "deploy", "state": "PENDING" }
            ] } } } }] },
            "comments": { "nodes": [] },
            "reviews": { "nodes": [] }
        }]
    } } } });
    let (prs, _) = parse_open_prs_page(&payload);
    assert_eq!(
        prs[0].pending_checks,
        vec!["ci / test", "Greptile Review", "deploy"]
    );
    assert!(prs[0].greptile_pending);
    assert!(prs[0].failed_checks.is_empty());
}

#[test]
fn ranks_issues_by_importance_and_filters_labels() {
    let mut issues = vec![
        Issue {
            number: 1,
            title: "Minor typo".into(),
            body: String::new(),
            url: "u1".into(),
            labels: vec!["low".into()],
            comments: 1,
            reactions: 0,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-03T00:00:00Z".into(),
        },
        Issue {
            number: 2,
            title: "Production crash".into(),
            body: String::new(),
            url: "u2".into(),
            labels: vec!["P0".into(), "bug".into()],
            comments: 2,
            reactions: 5,
            created_at: "2026-01-02T00:00:00Z".into(),
            updated_at: "2026-01-02T00:00:00Z".into(),
        },
        Issue {
            number: 3,
            title: "Ignored backlog".into(),
            body: String::new(),
            url: "u3".into(),
            labels: vec!["P0".into(), "wontfix".into()],
            comments: 0,
            reactions: 0,
            created_at: "2026-01-04T00:00:00Z".into(),
            updated_at: "2026-01-04T00:00:00Z".into(),
        },
    ];
    filter_and_sort_issues(&mut issues, &[], &["wontfix".into()], IssueSort::Importance);
    let numbers: Vec<u64> = issues.iter().map(|i| i.number).collect();
    assert_eq!(numbers, vec![2, 1]);
    assert_eq!(issue_branch_name(&issues[0]), "agent/gh-2-production-crash");
    assert_eq!(
        issue_number_from_branch("agent/gh-2-production-crash"),
        Some(2)
    );
}

#[test]
fn greptile_s_score_is_tied_to_the_commit_it_reviewed() {
    let head = "0123456789abcdef0123456789abcdef01234567";
    let payload = json!({ "data": { "repository": { "pullRequests": {
        "pageInfo": { "hasNextPage": false, "endCursor": null },
        "nodes": [{
            "number": 13, "title": "Reviewed", "url": "https://github.com/org/app/pull/13",
            "headRefName": "feat/d", "headRefOid": head,
            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "FAILURE", "contexts": { "nodes": [
                { "__typename": "CheckRun", "name": "e2e", "status": "COMPLETED", "conclusion": "CANCELLED" }
            ] } } } }] },
            "comments": { "nodes": [
                { "id": "c1", "updatedAt": "2026-12-03T10:00:00Z", "author": { "__typename": "Bot", "login": "greptile-apps" },
                  "body": format!("Confidence Score: 5/5\nLast reviewed commit: [\"feat: x\"](https://github.com/org/app/commit/{head})") }
            ] },
            "reviews": { "nodes": [] }
        }]
    } } } });
    let (prs, _) = parse_open_prs_page(&payload);
    let review = prs[0].greptile.as_ref().unwrap();
    assert_eq!(review.commit.as_deref(), Some(head));
    assert_eq!(prs[0].ci_state.as_deref(), Some("FAILURE"));
    assert_eq!(prs[0].cancelled_checks, vec!["e2e"]);
    assert!(prs[0].failed_checks.is_empty());
}

#[test]
fn a_pull_request_failed_once_its_checks_are_done() {
    use sheprd_automation::PrEvent;
    let check = |status: &str, conclusion: &str| json!({ "__typename": "CheckRun", "name": "ci", "status": status, "conclusion": conclusion });
    let pr = |rollup: Value| {
        let body = json!({ "data": { "repository": { "pullRequests": {
            "pageInfo": { "hasNextPage": false, "endCursor": null },
            "nodes": [{
                "number": 1, "title": "t", "url": "u", "headRefName": "b", "headRefOid": "abc",
                "reviewDecision": "CHANGES_REQUESTED", "mergeStateStatus": "DIRTY",
                "commits": { "nodes": [{ "commit": { "statusCheckRollup": rollup } }] },
            }],
        } } } });
        parse_open_prs_page(&body).0.remove(0)
    };
    let rolled = |state: &str, checks: Vec<Value>| {
        pr(json!({ "state": state, "contexts": { "nodes": checks } }))
    };
    let (failed, running, green, cancelled) = (
        check("COMPLETED", "FAILURE"),
        check("IN_PROGRESS", ""),
        check("COMPLETED", "SUCCESS"),
        check("COMPLETED", "CANCELLED"),
    );
    let ci = |pr: &PullRequest| {
        (
            happened(pr, PrEvent::CiFailed),
            happened(pr, PrEvent::CiPassed),
        )
    };
    assert_eq!(
        ci(&rolled("FAILURE", vec![failed.clone(), green.clone()])),
        (true, false)
    );
    // Still running: the list of failed checks is not complete yet.
    let early = rolled("FAILURE", vec![failed, running]);
    assert_eq!(ci(&early), (false, false));
    assert!(happened(&early, PrEvent::CheckFailed));
    assert_eq!(ci(&rolled("SUCCESS", vec![green.clone()])), (false, true));
    assert_eq!(ci(&rolled("FAILURE", vec![cancelled])), (false, false));
    // A failure past the checks the query lists.
    assert_eq!(ci(&rolled("FAILURE", vec![green])), (true, false));
    let unchecked = pr(json!(null));
    assert_eq!(ci(&unchecked), (false, false));
    assert!(happened(&unchecked, PrEvent::ChangesRequested));
    assert!(happened(&unchecked, PrEvent::Conflicts));
    assert!(!happened(&unchecked, PrEvent::Approved));
}
