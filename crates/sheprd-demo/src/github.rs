//! In-process GitHub GraphQL and REST responder for demo mode.
//! Answers profile, pull requests, checks, reviews, issues, Dependabot alerts,
//! private vulnerability reports, and Actions job logs without opening any
//! network socket. Mutations are recorded in the demo [`Journal`].

use crate::{
    journal::{Effect, Journal},
    repos::{OWNER, feature_branch},
};
use chrono::{Duration, Utc};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, PoisonError},
};

type CommentStore = Arc<Mutex<HashMap<(String, u64), Vec<Value>>>>;

/// One demo GitHub responder shared across the demo app.
#[derive(Clone)]
pub struct DemoGitHub {
    journal: Journal,
    host: String,
    merged: Arc<Mutex<HashSet<(String, u64)>>>,
    drafts: Arc<Mutex<HashMap<String, bool>>>,
    added_comments: CommentStore,
    /// When true (the `pr-failing-checks` scenario), every repo's active
    /// checkout PR has failing CI checks.
    failing_primary: bool,
}

/// Answer produced by [`DemoGitHub::handle`].
pub enum Reply {
    Json(u16, Value),
    Text(u16, String),
}

impl DemoGitHub {
    pub fn new(host: impl Into<String>, journal: Journal, failing_primary: bool) -> Self {
        Self {
            journal,
            host: host.into(),
            merged: Arc::new(Mutex::new(HashSet::new())),
            drafts: Arc::default(),
            added_comments: Arc::new(Mutex::new(HashMap::new())),
            failing_primary,
        }
    }

    pub fn handle(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let base_path = path.split('?').next().unwrap_or(path);
        match (method, base_path) {
            ("GET", "/user") => Reply::Json(
                200,
                json!({
                    "login": "demo-engineer",
                    "name": "Demo Engineer",
                    "avatar_url": ""
                }),
            ),
            ("GET", "/user/installations") => Reply::Json(200, json!({ "installations": [] })),
            ("POST", "/graphql") => self.graphql(body),
            ("PUT", p) if p.contains("/pulls/") && p.ends_with("/merge") => self.rest_merge(p),
            ("GET", p) if p.ends_with("/private-vulnerability-reporting") => {
                Reply::Json(200, json!({ "enabled": true }))
            }
            ("GET", p) if p.ends_with("/security-advisories") => {
                let repo = repo_from_path(p).unwrap_or("acme-api");
                Reply::Json(200, Value::Array(advisories_for(repo)))
            }
            ("GET", p) if p.ends_with("/dependabot/alerts") => Reply::Json(200, json!([])),
            ("GET", p) if p.contains("/actions/jobs/") && p.ends_with("/logs") => Reply::Text(
                200,
                "2026-12-06T12:04:11Z running 14 tests\n\
                 2026-12-06T12:04:12Z test rate_limit::burst_window ... FAILED\n\
                 2026-12-06T12:04:12Z assertion `left == right` failed: expected 429 Too Many Requests\n\
                 2026-12-06T12:04:12Z   left: 200\n\
                 2026-12-06T12:04:12Z  right: 429\n\
                 2026-12-06T12:04:12Z ##[error]Process completed with exit code 101.\n"
                    .to_owned(),
            ),
            _ => Reply::Json(200, json!({})),
        }
    }

    fn rest_merge(&self, path: &str) -> Reply {
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let (owner, repo, number) = match parts.as_slice() {
            ["repos", owner, repo, "pulls", num, "merge"] => {
                (*owner, *repo, num.parse::<u64>().unwrap_or(0))
            }
            _ => (OWNER, "acme-api", 0),
        };
        if number > 0 {
            self.merged
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert((repo.to_owned(), number));
        }
        self.journal.record(
            Effect::PrAction,
            &self.host,
            None,
            format!("Would have merged {owner}/{repo}#{number}"),
        );
        Reply::Json(
            200,
            json!({
                "sha": "9f8e7d6c5b4a32109876543210fedcba98765432",
                "merged": true,
                "message": "Pull Request successfully merged"
            }),
        )
    }

    fn graphql(&self, body: Option<&Value>) -> Reply {
        let query = body
            .and_then(|b| b.get("query"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let variables = body.and_then(|b| b.get("variables"));
        let trimmed = query.trim_start();
        if trimmed.starts_with("mutation") {
            return self.graphql_mutation(query, variables);
        }
        if query.contains("p0: repository(") {
            return self.graphql_batch(query, variables);
        }
        let owner = variables
            .and_then(|v| v.get("owner"))
            .and_then(Value::as_str)
            .unwrap_or(OWNER);
        let repo = variables
            .and_then(|v| v.get("repo"))
            .and_then(Value::as_str)
            .unwrap_or("acme-api");
        if query.contains("vulnerabilityAlerts") {
            return Reply::Json(
                200,
                json!({
                    "data": {
                        "repository": {
                            "hasVulnerabilityAlertsEnabled": true,
                            "vulnerabilityAlerts": {
                                "totalCount": alerts_for(repo).len(),
                                "nodes": alerts_for(repo)
                            }
                        }
                    }
                }),
            );
        }
        let mut repo_obj = Map::new();
        repo_obj.insert("nameWithOwner".into(), json!(format!("{owner}/{repo}")));
        repo_obj.insert("mergeCommitAllowed".into(), json!(true));
        repo_obj.insert("squashMergeAllowed".into(), json!(true));
        repo_obj.insert("rebaseMergeAllowed".into(), json!(true));

        let prs = self.prs_for(owner, repo);
        if query.contains("pullRequest(number:") {
            let number = variables
                .and_then(|v| v.get("number"))
                .and_then(Value::as_u64)
                .unwrap_or(101);
            let found = prs
                .iter()
                .find(|pr| pr["number"].as_u64() == Some(number))
                .cloned()
                .unwrap_or(Value::Null);
            repo_obj.insert("pullRequest".into(), found);
        }
        if query.contains("pullRequests(") {
            let branch_filter = variables
                .and_then(|v| v.get("branch"))
                .and_then(Value::as_str);
            let states: Option<Vec<&str>> = variables
                .and_then(|v| v.get("states"))
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).collect());
            let open_only =
                query.contains("states: OPEN") && !query.contains("states: [OPEN, CLOSED, MERGED]");
            let nodes: Vec<Value> = prs
                .into_iter()
                .filter(|pr| {
                    if let Some(branch) = branch_filter {
                        pr["headRefName"].as_str() == Some(branch)
                    } else if open_only {
                        pr["state"].as_str() == Some("OPEN")
                    } else if let Some(allowed) = &states {
                        pr["state"].as_str().is_some_and(|s| allowed.contains(&s))
                    } else {
                        true
                    }
                })
                .collect();
            repo_obj.insert(
                "pullRequests".into(),
                json!({
                    "pageInfo": { "hasNextPage": false, "endCursor": Value::Null },
                    "nodes": nodes
                }),
            );
        }
        if query.contains("issues(") {
            let issues = issues_for(owner, repo);
            repo_obj.insert(
                "issues".into(),
                json!({
                    "pageInfo": { "hasNextPage": false, "endCursor": Value::Null },
                    "nodes": issues
                }),
            );
        }
        Reply::Json(200, json!({ "data": { "repository": repo_obj } }))
    }

    fn graphql_batch(&self, query: &str, variables: Option<&Value>) -> Reply {
        let mut data = Map::new();
        let vars = variables.and_then(Value::as_object);
        for index in 0..32usize {
            let alias = format!("p{index}");
            if !query.contains(&format!("{alias}: repository(")) {
                break;
            }
            let owner = vars
                .and_then(|v| v.get(&format!("o{index}")))
                .and_then(Value::as_str)
                .unwrap_or(OWNER);
            let repo = vars
                .and_then(|v| v.get(&format!("r{index}")))
                .and_then(Value::as_str)
                .unwrap_or("acme-api");
            let prs = self.prs_for(owner, repo);
            let mut obj = Map::new();
            obj.insert("nameWithOwner".into(), json!(format!("{owner}/{repo}")));
            obj.insert("mergeCommitAllowed".into(), json!(true));
            obj.insert("squashMergeAllowed".into(), json!(true));
            obj.insert("rebaseMergeAllowed".into(), json!(true));
            if let Some(branch) = vars
                .and_then(|v| v.get(&format!("b{index}")))
                .and_then(Value::as_str)
            {
                let nodes: Vec<Value> = prs
                    .into_iter()
                    .filter(|pr| pr["headRefName"].as_str() == Some(branch))
                    .collect();
                obj.insert(
                    "pullRequests".into(),
                    json!({ "pageInfo": { "hasNextPage": false }, "nodes": nodes }),
                );
            } else if let Some(number) = vars
                .and_then(|v| v.get(&format!("n{index}")))
                .and_then(Value::as_u64)
            {
                let found = prs
                    .into_iter()
                    .find(|pr| pr["number"].as_u64() == Some(number))
                    .unwrap_or(Value::Null);
                obj.insert("pullRequest".into(), found);
            }
            data.insert(alias, Value::Object(obj));
        }
        Reply::Json(200, json!({ "data": data }))
    }

    fn graphql_mutation(&self, query: &str, variables: Option<&Value>) -> Reply {
        let effect = if query.contains("Issue") || query.contains("issue") {
            Effect::IssueAction
        } else {
            Effect::PrAction
        };
        let label = query
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("GraphQL mutation")
            .trim();
        let target_id = variables
            .and_then(|v| {
                v.get("id")
                    .or_else(|| v.get("pullRequestId"))
                    .or_else(|| v.get("subject"))
                    .or_else(|| v.get("subjectId"))
            })
            .and_then(Value::as_str)
            .unwrap_or("demo");
        let parsed_target = parse_demo_pr_id(target_id);
        let pr_url = parsed_target
            .as_ref()
            .map(|(repo, number)| format!("https://github.com/{OWNER}/{repo}/pull/{number}"))
            .unwrap_or_else(|| format!("https://github.com/{OWNER}/acme-api/pull/142"));

        if query.contains("mergePullRequest")
            && let Some((repo, number)) = &parsed_target
        {
            self.merged
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert((repo.clone(), *number));
        }

        let mut comment_url = format!("{pr_url}#issuecomment-1001");
        if query.contains("addComment")
            && let Some((repo, number)) = &parsed_target
        {
            let body = variables
                .and_then(|v| v.get("body"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let mut store = self
                .added_comments
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let list = store.entry((repo.clone(), *number)).or_default();
            let seq = 1001 + list.len() as u64;
            comment_url = format!("{pr_url}#issuecomment-{seq}");
            list.push(json!({
                "author": { "__typename": "User", "login": "demo-engineer", "avatarUrl": Value::Null },
                "body": body,
                "createdAt": Utc::now().to_rfc3339()
            }));
        }

        self.journal.record(
            effect,
            &self.host,
            None,
            format!("Would have run GitHub mutation ({target_id}): {label}"),
        );
        for (action, draft) in [
            ("convertPullRequestToDraft", true),
            ("markPullRequestReadyForReview", false),
        ] {
            if !query.contains(action) {
                continue;
            }
            let Some((repo, number)) = parsed_target.as_ref() else {
                return Reply::Json(404, Value::Null);
            };
            self.drafts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(target_id.to_owned(), draft);
            // Return the same head and merge status as the next read, including
            // the scenario's failing checks and its repository-specific state.
            let pr = self
                .prs_for(OWNER, repo)
                .into_iter()
                .find(|pr| pr["number"] == *number);
            return Reply::Json(200, json!({"data": {(action): {"pullRequest": pr}}}));
        }
        Reply::Json(
            200,
            json!({
                "data": {
                    "mergePullRequest": { "pullRequest": { "state": "MERGED", "url": pr_url } },
                    "addComment": { "commentEdge": { "node": { "id": "IC_demo_1", "url": comment_url } } },
                    "dequeuePullRequest": { "mergeQueueEntry": { "pullRequest": { "url": pr_url } } },
                    "closePullRequest": { "pullRequest": { "state": "CLOSED" } },
                    "reopenPullRequest": { "pullRequest": { "state": "OPEN" } }
                }
            }),
        )
    }

    fn prs_for(&self, owner: &str, repo: &str) -> Vec<Value> {
        let now = Utc::now();
        let merged = self.merged.lock().unwrap_or_else(PoisonError::into_inner);
        let added_comments = self
            .added_comments
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let primary_branch = feature_branch(repo);
        let primary_failing = self.failing_primary || repo == "infra";
        let state_of = |number: u64, default: &'static str| -> &'static str {
            if merged.contains(&(repo.to_owned(), number)) {
                "MERGED"
            } else {
                default
            }
        };
        let extra_of = |number: u64| -> Vec<Value> {
            added_comments
                .get(&(repo.to_owned(), number))
                .cloned()
                .unwrap_or_default()
        };
        let mut prs = vec![
            pr_node(
                owner,
                repo,
                142,
                &format!("Add {primary_branch} support with regression tests"),
                "Implements the feature cleanly behind the existing wire contract and adds unit tests.",
                state_of(142, "OPEN"),
                false,
                &primary_branch,
                "main",
                if primary_failing {
                    "CHANGES_REQUESTED"
                } else {
                    "APPROVED"
                },
                if primary_failing { "UNSTABLE" } else { "CLEAN" },
                if primary_failing {
                    "FAILURE"
                } else {
                    "SUCCESS"
                },
                184,
                42,
                6,
                now - Duration::hours(3),
                now - Duration::minutes(14),
            ),
            pr_node(
                owner,
                repo,
                139,
                "Tighten backoff jitter on reconnect loop",
                "Failing integration check reproduces the flake under heavy load.",
                state_of(139, "OPEN"),
                false,
                "fix/reconnect-jitter",
                "main",
                "REVIEW_REQUIRED",
                "UNSTABLE",
                "FAILURE",
                67,
                19,
                3,
                now - Duration::hours(9),
                now - Duration::minutes(41),
            ),
            pr_node(
                owner,
                repo,
                136,
                "WIP: Streamline metrics batch serialization",
                "Draft benchmark comparison before wiring the batching writer.",
                state_of(136, "OPEN"),
                true,
                "perf/metrics-batch",
                "main",
                "REVIEW_REQUIRED",
                "BLOCKED",
                "PENDING",
                312,
                88,
                9,
                now - Duration::days(1),
                now - Duration::hours(2),
            ),
            pr_node(
                owner,
                repo,
                128,
                "Fix graceful shutdown timeout on worker pool",
                "Ensures pending tasks flush before exit.",
                "MERGED",
                false,
                "fix/worker-shutdown",
                "main",
                "APPROVED",
                "CLEAN",
                "SUCCESS",
                45,
                11,
                2,
                now - Duration::days(2),
                now - Duration::hours(18),
            ),
        ];
        let drafts = self.drafts.lock().unwrap_or_else(PoisonError::into_inner);
        for pr in &mut prs {
            if let Some(draft) = pr["id"].as_str().and_then(|id| drafts.get(id)) {
                pr["isDraft"] = json!(draft);
            }
            if let Some(number) = pr["number"].as_u64() {
                let extra = extra_of(number);
                if !extra.is_empty()
                    && let Some(nodes) = pr["comments"]["nodes"].as_array_mut()
                {
                    nodes.extend(extra);
                    let total = nodes.len();
                    pr["comments"]["totalCount"] = json!(total);
                }
            }
        }
        prs
    }
}

fn parse_demo_pr_id(id: &str) -> Option<(String, u64)> {
    let rest = id.strip_prefix("PR_demo_")?;
    let (repo, num) = rest.rsplit_once('_')?;
    let number = num.parse::<u64>().ok()?;
    Some((repo.to_owned(), number))
}

#[allow(clippy::too_many_arguments)]
fn pr_node(
    owner: &str,
    repo: &str,
    number: u64,
    title: &str,
    body: &str,
    state: &str,
    is_draft: bool,
    head_ref: &str,
    base_ref: &str,
    review_decision: &str,
    merge_state: &str,
    ci_conclusion: &str,
    additions: u64,
    deletions: u64,
    changed_files: u64,
    created_at: chrono::DateTime<Utc>,
    updated_at: chrono::DateTime<Utc>,
) -> Value {
    let check_status = if ci_conclusion == "PENDING" {
        "IN_PROGRESS"
    } else {
        "COMPLETED"
    };
    let check_conclusion = if ci_conclusion == "PENDING" {
        Value::Null
    } else {
        json!(ci_conclusion)
    };
    let head_oid = format!("a1b2c3d4e5f60718293a4b5c6d7e8f90{:08x}", number);
    let base_oid = "0123456789abcdef0123456789abcdef01234567";
    let checks = vec![
        json!({
            "__typename": "CheckRun",
            "name": "Format, lint, and test (macos-15)",
            "status": "COMPLETED",
            "conclusion": "SUCCESS",
            "databaseId": 900_000 + number * 10 + 1,
            "detailsUrl": format!("https://github.com/{owner}/{repo}/actions/runs/900001")
        }),
        json!({
            "__typename": "CheckRun",
            "name": "Integration suite (ubuntu-24.04)",
            "status": check_status,
            "conclusion": check_conclusion,
            "databaseId": 900_000 + number * 10 + 2,
            "detailsUrl": format!("https://github.com/{owner}/{repo}/actions/runs/900002")
        }),
    ];
    let commits = json!({
        "totalCount": 3,
        "nodes": [{
            "commit": {
                "statusCheckRollup": {
                    "state": ci_conclusion,
                    "contexts": {
                        "pageInfo": { "hasNextPage": false },
                        "nodes": checks
                    }
                }
            }
        }]
    });
    let labels = json!({
        "nodes": [
            { "name": if is_draft { "wip" } else if ci_conclusion == "FAILURE" { "ci-failure" } else { "ready" } }
        ]
    });
    let review_requests = json!({
        "nodes": [
            { "requestedReviewer": { "__typename": "User", "login": "maya-chen" } }
        ]
    });
    let mut pr = Map::new();
    pr.insert("id".into(), json!(format!("PR_demo_{repo}_{number}")));
    pr.insert("number".into(), json!(number));
    pr.insert(
        "url".into(),
        json!(format!("https://github.com/{owner}/{repo}/pull/{number}")),
    );
    pr.insert("title".into(), json!(title));
    pr.insert("body".into(), json!(body));
    pr.insert("state".into(), json!(state));
    pr.insert("isDraft".into(), json!(is_draft));
    pr.insert("headRefName".into(), json!(head_ref));
    pr.insert("headRefOid".into(), json!(head_oid));
    pr.insert("baseRefName".into(), json!(base_ref));
    pr.insert("baseRefOid".into(), json!(base_oid));
    pr.insert("additions".into(), json!(additions));
    pr.insert("deletions".into(), json!(deletions));
    pr.insert("changedFiles".into(), json!(changed_files));
    pr.insert("createdAt".into(), json!(created_at.to_rfc3339()));
    pr.insert("updatedAt".into(), json!(updated_at.to_rfc3339()));
    pr.insert("author".into(), json!({ "login": "demo-engineer" }));
    let seeded_comments = vec![
        json!({
            "author": { "__typename": "User", "login": "maya-chen", "avatarUrl": Value::Null },
            "body": format!("Reviewed `{head_ref}` — the wire compatibility and test coverage look solid."),
            "createdAt": (updated_at - Duration::minutes(42)).to_rfc3339()
        }),
        json!({
            "author": { "__typename": "User", "login": "alex-rivera", "avatarUrl": Value::Null },
            "body": if ci_conclusion == "FAILURE" {
                "Left a note on the failing integration test; looks like a deterministic tick edge case."
            } else {
                "Checked the retry metrics locally and confirmed steady throughput."
            },
            "createdAt": (updated_at - Duration::minutes(18)).to_rfc3339()
        }),
    ];
    let seeded_reviews = json!({
        "nodes": [{
            "author": { "__typename": "User", "login": "maya-chen", "avatarUrl": Value::Null },
            "state": if review_decision == "CHANGES_REQUESTED" { "CHANGES_REQUESTED" } else { "APPROVED" },
            "body": if review_decision == "CHANGES_REQUESTED" {
                "Please address the failing burst-window check before merging."
            } else {
                "Looks good to merge once CI finishes."
            },
            "submittedAt": (updated_at - Duration::minutes(30)).to_rfc3339()
        }]
    });
    let seeded_threads = json!({
        "nodes": [{
            "isResolved": ci_conclusion != "FAILURE",
            "path": "src/lib.rs",
            "comments": {
                "totalCount": 1,
                "nodes": [{
                    "author": { "__typename": "User", "login": "alex-rivera", "avatarUrl": Value::Null },
                    "body": "Keep the window boundary check strictly `<=` so ticks never drift.",
                    "createdAt": (updated_at - Duration::minutes(25)).to_rfc3339()
                }]
            }
        }]
    });
    pr.insert("labels".into(), labels);
    pr.insert(
        "comments".into(),
        json!({ "totalCount": seeded_comments.len(), "nodes": seeded_comments }),
    );
    pr.insert("reviews".into(), seeded_reviews);
    pr.insert("reviewThreads".into(), seeded_threads);
    pr.insert("mergeStateStatus".into(), json!(merge_state));
    pr.insert("reviewDecision".into(), json!(review_decision));
    pr.insert("reviewRequests".into(), review_requests);
    pr.insert("isInMergeQueue".into(), json!(false));
    pr.insert("isMergeQueueEnabled".into(), json!(false));
    pr.insert("isCrossRepository".into(), json!(false));
    pr.insert("headRepositoryOwner".into(), json!({ "login": owner }));
    pr.insert(
        "headRepository".into(),
        json!({ "name": repo, "nameWithOwner": format!("{owner}/{repo}") }),
    );
    pr.insert("stackEntry".into(), Value::Null);
    pr.insert("stack".into(), Value::Null);
    pr.insert("mergeQueueEntry".into(), Value::Null);
    pr.insert("commits".into(), commits);
    Value::Object(pr)
}

fn issues_for(owner: &str, repo: &str) -> Vec<Value> {
    let now = Utc::now();
    let specs: &[(&str, &str, &str, i64)] = &[
        (
            "Intermittent timeout under burst traffic",
            "Requests over 500 req/s occasionally hit the 5s read deadline before draining.",
            "bug",
            4,
        ),
        (
            "Add structured audit log export",
            "Allow exporting weekly activity summaries as NDJSON for compliance checks.",
            "enhancement",
            19,
        ),
        (
            "Document zero-downtime migration rollout",
            "Step-by-step guide for rolling schema changes across staging and production.",
            "documentation",
            48,
        ),
    ];
    specs
        .iter()
        .enumerate()
        .map(|(i, (title, body, label, hours))| {
            let number = 210 + i as u64;
            let created = now - Duration::hours(*hours + 6);
            let updated = now - Duration::hours(*hours);
            json!({
                "number": number,
                "title": format!("{title} ({repo})"),
                "body": body,
                "state": "OPEN",
                "url": format!("https://github.com/{owner}/{repo}/issues/{number}"),
                "createdAt": created.to_rfc3339(),
                "updatedAt": updated.to_rfc3339(),
                "author": { "login": if i % 2 == 0 { "alex-rivera" } else { "maya-chen" } },
                "labels": { "nodes": [{ "name": label }] },
                "comments": { "totalCount": i + 1 }
            })
        })
        .collect()
}

fn alerts_for(repo: &str) -> Vec<Value> {
    let now = Utc::now();
    match repo {
        "acme-api" => vec![
            alert_node(
                12,
                "HIGH",
                "hyper-util",
                "RUST",
                "< 0.1.14",
                Some("0.1.14"),
                "Cargo.lock",
                "GHSA-demo-4102-a9b1",
                "Request smuggling on malformed chunked transfer headers",
                now - Duration::days(2),
            ),
            alert_node(
                11,
                "MODERATE",
                "jsonwebtoken",
                "RUST",
                "< 9.3.2",
                Some("9.3.2"),
                "Cargo.lock",
                "GHSA-demo-3891-c4d2",
                "Lax audience claim matching when empty list is supplied",
                now - Duration::days(6),
            ),
        ],
        "acme-web" => vec![alert_node(
            7,
            "CRITICAL",
            "vite",
            "NPM",
            "< 6.2.6",
            Some("6.2.6"),
            "package-lock.json",
            "GHSA-demo-9920-f1e3",
            "Dev server path traversal bypass on Windows and symlinked assets",
            now - Duration::hours(14),
        )],
        _ => vec![alert_node(
            3,
            "MODERATE",
            "openssl",
            "RUST",
            "< 0.10.72",
            Some("0.10.72"),
            "Cargo.lock",
            "GHSA-demo-1044-b7a8",
            "Excessive memory allocation parsing crafted PKCS#12 payloads",
            now - Duration::days(9),
        )],
    }
}

#[allow(clippy::too_many_arguments)]
fn alert_node(
    number: u64,
    severity: &str,
    package: &str,
    ecosystem: &str,
    vulnerable: &str,
    patched: Option<&str>,
    manifest: &str,
    ghsa_id: &str,
    summary: &str,
    created_at: chrono::DateTime<Utc>,
) -> Value {
    json!({
        "number": number,
        "createdAt": created_at.to_rfc3339(),
        "vulnerableManifestPath": manifest,
        "securityVulnerability": {
            "severity": severity,
            "vulnerableVersionRange": vulnerable,
            "firstPatchedVersion": patched.map(|id| json!({ "identifier": id })),
            "package": { "name": package, "ecosystem": ecosystem },
            "advisory": { "ghsaId": ghsa_id, "summary": summary }
        }
    })
}

fn advisories_for(repo: &str) -> Vec<Value> {
    let now = Utc::now();
    if repo == "acme-api" {
        vec![json!({
            "ghsa_id": "GHSA-demo-7712-e5c9",
            "summary": "Session cookie not rotated after privilege escalation in admin endpoint",
            "state": "triage",
            "severity": "high",
            "author": { "login": "security-researcher" },
            "created_at": (now - Duration::hours(8)).to_rfc3339()
        })]
    } else {
        Vec::new()
    }
}

fn repo_from_path(path: &str) -> Option<&str> {
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if parts.len() >= 3 && parts[0] == "repos" {
        Some(parts[2])
    } else {
        None
    }
}
