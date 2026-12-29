#![allow(clippy::unwrap_used)]

use super::*;
use serde_json::json;

fn nudges(event: &str, mut body: Value) -> Vec<Nudge> {
    body["repository"] = json!({ "full_name": "Org/App", "default_branch": "main" });
    of(Some(event), &json!({ "body": body }), Some("org/app"))
}

fn nudge(kind: Kind, target: Target) -> Nudge {
    Nudge::new("org/app", kind, target).unwrap()
}

#[test]
fn each_event_names_only_what_to_read_again() {
    let sha = "a".repeat(40);
    let pull = |kind| vec![nudge(kind, Target::Pull(7))];
    let same = json!({ "repo": { "full_name": "org/app" }, "ref": "fix" });
    let base = json!({ "repo": { "full_name": "org/app" } });
    let pr = json!({ "number": 7, "title": "ignore this", "head": same, "base": base });

    assert_eq!(
        nudges(
            "pull_request",
            json!({ "action": "opened", "pull_request": pr })
        ),
        [
            nudge(Kind::PullRequest, Target::Pull(7)),
            nudge(Kind::PullRequest, Target::Branch("fix".into())),
        ]
    );
    let mut fork = pr.clone();
    fork["head"]["repo"]["full_name"] = json!("evil/app");
    assert_eq!(
        nudges(
            "pull_request",
            json!({ "action": "opened", "pull_request": fork })
        ),
        pull(Kind::PullRequest)
    );
    assert!(
        nudges(
            "pull_request",
            json!({ "action": "labeled", "pull_request": pr })
        )
        .is_empty()
    );
    for event in ["check_run", "check_suite", "workflow_run"] {
        let body = |action: &str| json!({ "action": action, event: { "head_sha": sha } });
        assert_eq!(
            nudges(event, body("completed")),
            [nudge(Kind::Checks, Target::Head(sha.clone()))]
        );
        assert!(nudges(event, body("created")).is_empty());
    }
    let status = |state: &str| nudges("status", json!({ "state": state, "sha": sha }));
    assert_eq!(
        status("failure"),
        [nudge(Kind::Checks, Target::Head(sha.clone()))]
    );
    assert!(status("pending").is_empty());
    for action in ["review_requested", "converted_to_draft", "enqueued"] {
        assert_eq!(
            nudges(
                "pull_request",
                json!({ "action": action, "pull_request": pr })
            ),
            pull(Kind::PullRequest)
        );
    }
    assert_eq!(
        nudges(
            "pull_request_review_thread",
            json!({ "action": "resolved", "pull_request": pr })
        ),
        pull(Kind::Review)
    );
    assert_eq!(
        nudges("push", json!({ "ref": "refs/heads/main" })),
        [nudge(Kind::Base, Target::Branch("main".into()))]
    );
    assert!(nudges("push", json!({ "ref": "refs/heads/fix" })).is_empty());

    let greptile = json!({ "login": "greptile-apps[bot]", "type": "Bot" });
    let impostor = json!({ "login": "greptile-apps[bot]", "type": "User" });
    let sam = json!({ "login": "sam", "type": "User" });
    for (user, comment, review) in [
        (greptile, Kind::Greptile, Kind::Greptile),
        (impostor, Kind::Comment, Kind::Review),
        (sam, Kind::Comment, Kind::Review),
    ] {
        assert_eq!(
            nudges(
                "issue_comment",
                json!({ "action": "edited", "issue": { "number": 7, "pull_request": {} },
                        "comment": { "user": user } })
            ),
            pull(comment)
        );
        assert_eq!(
            nudges(
                "pull_request_review",
                json!({ "action": "submitted", "pull_request": pr, "review": { "user": user } })
            ),
            pull(review)
        );
    }
    // A plain issue's comment.
    assert!(nudges("issue_comment", json!({ "issue": { "number": 7 } })).is_empty());
}

#[test]
fn a_delivery_about_another_repository_is_no_nudge() {
    let data = json!({ "body": { "repository": { "full_name": "org/other" },
        "action": "synchronize", "pull_request": { "number": 7 } } });
    assert!(of(Some("pull_request"), &data, Some("org/app")).is_empty());
    assert_eq!(of(Some("pull_request"), &data, None).len(), 1);
}

#[test]
fn a_burst_is_sent_once_now_and_once_after_the_hold() {
    let queue = Queue::default();
    let one = nudge(Kind::Checks, Target::Head("a".repeat(40)));
    queue.push(vec![one.clone(); 50]);
    assert_eq!(queue.take_due(100), std::slice::from_ref(&one));
    queue.push([one.clone()]);
    queue.push([one.clone()]);
    assert!(queue.take_due(119).is_empty());
    assert_eq!(queue.take_due(120), std::slice::from_ref(&one));
    assert!(queue.take_due(200).is_empty());
    // The clock went back: not held until it catches up.
    queue.push([one]);
    assert_eq!(queue.take_due(50).len(), 1);
}

#[test]
fn at_most_so_many_go_out_a_minute_and_the_rest_wait() {
    let queue = Queue::default();
    queue.push((1..=100).map(|n| nudge(Kind::Review, Target::Pull(n))));
    assert_eq!(queue.take_due(0).len(), PER_MINUTE);
    assert!(queue.take_due(59).is_empty());
    let next = queue.take_due(60);
    assert_eq!(next[0], nudge(Kind::Review, Target::Pull(31)));
    assert_eq!(next.len(), PER_MINUTE);
    assert_eq!(queue.take_due(120).len(), WAITING - 2 * PER_MINUTE);
}
