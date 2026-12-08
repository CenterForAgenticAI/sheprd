use super::*;

#[test]
fn graphql_marks_review_threads_truncated_when_more_than_one_page_exists() {
    let payload = serde_json::json!({
        "data": {
            "repository": {
                "nameWithOwner": "example/project",
                "pullRequests": {
                    "pageInfo": { "hasNextPage": false },
                    "nodes": [{
                        "number": 42,
                        "url": "https://github.com/example/project/pull/42",
                        "title": "Large review",
                        "state": "OPEN",
                        "isDraft": false,
                        "headRefName": "feature",
                        "baseRefName": "main",
                        "additions": 10,
                        "deletions": 2,
                        "changedFiles": 1,
                        "updatedAt": "now",
                        "mergeStateStatus": "CLEAN",
                        "reviewDecision": "REVIEW_REQUIRED",
                        "headRepositoryOwner": { "login": "example" },
                        "comments": { "totalCount": 3 },
                        "commits": { "totalCount": 2, "nodes": [] },
                        "reviewThreads": {
                            "totalCount": 120,
                            "pageInfo": { "hasNextPage": true },
                            "nodes": [
                                { "isResolved": true, "comments": { "totalCount": 3 } },
                                { "isResolved": false, "comments": { "totalCount": 5 } }
                            ]
                        }
                    }]
                }
            }
        }
    });
    let pr = parse_graphql(
        payload,
        &crate::Server::GitHub,
        "example",
        "project",
        "feature",
        None,
    )
    .unwrap()
    .unwrap();
    assert_eq!(pr.commits_count, 2);
    assert_eq!(pr.comments_count, 3);
    assert_eq!(pr.review_threads_total, 120);
    assert_eq!(pr.review_comments_count, 8);
    assert_eq!(pr.review_threads_unresolved, 1);
    assert!(pr.review_threads_truncated);
}
