use super::*;
use crate::github::GreptileReview;

fn pr() -> PullRequest {
    PullRequest {
        number: 1862,
        title: "feat: chat automations".to_owned(),
        url: "https://github.com/org/app/pull/1862".to_owned(),
        head_branch: "worktree/brave-meadow".to_owned(),
        base_branch: "main".to_owned(),
        head_sha: "abc".to_owned(),
        cross_repository: false,
        head_owner: Some("org".to_owned()),
        base_owner: Some("org".to_owned()),
        review_decision: None,
        merge_state: Some("CLEAN".to_owned()),
        failed_checks: Vec::new(),
        pending_checks: Vec::new(),
        cancelled_checks: Vec::new(),
        ci_state: Some("SUCCESS".to_owned()),
        greptile_pending: false,
        greptile: Some(GreptileReview {
            score: 5,
            fingerprint: "g".to_owned(),
            commit: Some("abc".to_owned()),
        }),
    }
}

fn passed(gate: PrGate) -> bool {
    matches!(gate, PrGate::Passed(_))
}

fn pending(gate: PrGate) -> bool {
    matches!(gate, PrGate::Pending(_))
}

#[test]
fn a_green_pull_request_passes_every_requirement() {
    let pr = PullRequest {
        review_decision: Some("APPROVED".to_owned()),
        ..pr()
    };
    for requires in [
        PrCheck::NoConflicts,
        PrCheck::CiPassed,
        PrCheck::Greptile5,
        PrCheck::Approved,
    ] {
        assert!(passed(github::gate(&pr, requires)), "{requires:?}");
    }
}

#[test]
fn conflicts_fail_and_unknown_mergeability_waits() {
    let dirty = PullRequest {
        merge_state: Some("DIRTY".to_owned()),
        ..pr()
    };
    assert!(matches!(
        github::gate(&dirty, PrCheck::NoConflicts),
        PrGate::Failed(_)
    ));
    let unknown = PullRequest {
        merge_state: Some("UNKNOWN".to_owned()),
        ..pr()
    };
    assert!(pending(github::gate(&unknown, PrCheck::NoConflicts)));
}

#[test]
fn a_failed_check_fails_ci_even_while_others_run() {
    let pr = PullRequest {
        failed_checks: vec!["lint".to_owned()],
        pending_checks: vec!["test".to_owned()],
        ..pr()
    };
    assert_eq!(
        github::gate(&pr, PrCheck::CiPassed),
        PrGate::Failed("failed: lint".to_owned())
    );
    let running = PullRequest {
        failed_checks: Vec::new(),
        ..pr
    };
    assert!(pending(github::gate(&running, PrCheck::CiPassed)));
}

#[test]
fn ci_follows_github_s_verdict_past_the_listed_checks() {
    let unlisted = PullRequest {
        ci_state: Some("FAILURE".to_owned()),
        ..pr()
    };
    assert_eq!(
        github::gate(&unlisted, PrCheck::CiPassed),
        PrGate::Failed("checks did not pass (failure)".to_owned())
    );
    let running = PullRequest {
        ci_state: Some("PENDING".to_owned()),
        ..pr()
    };
    assert!(pending(github::gate(&running, PrCheck::CiPassed)));
    let cancelled = PullRequest {
        cancelled_checks: vec!["test".to_owned()],
        ..pr()
    };
    assert_eq!(
        github::gate(&cancelled, PrCheck::CiPassed),
        PrGate::Failed("cancelled: test".to_owned())
    );
    let none = PullRequest {
        ci_state: None,
        ..pr()
    };
    assert!(passed(github::gate(&none, PrCheck::CiPassed)));
}

#[test]
fn an_earlier_commit_s_score_does_not_pass_this_one() {
    let stale = PullRequest {
        head_sha: "def".to_owned(),
        ..pr()
    };
    assert_eq!(
        github::gate(&stale, PrCheck::Greptile5),
        PrGate::Pending("Greptile has not reviewed def yet".to_owned())
    );
}

#[test]
fn greptile_waits_for_a_review_of_this_commit() {
    let four = PullRequest {
        greptile: Some(GreptileReview {
            score: 4,
            fingerprint: "g".to_owned(),
            commit: Some("abc".to_owned()),
        }),
        ..pr()
    };
    assert_eq!(
        github::gate(&four, PrCheck::Greptile5),
        PrGate::Failed("Greptile 4/5".to_owned())
    );
    let reviewing = PullRequest {
        greptile_pending: true,
        ..four
    };
    assert!(pending(github::gate(&reviewing, PrCheck::Greptile5)));
    let none = PullRequest {
        greptile: None,
        ..pr()
    };
    assert!(pending(github::gate(&none, PrCheck::Greptile5)));
}

#[test]
fn values_carry_what_the_prompts_name() {
    let pr = PullRequest {
        failed_checks: vec!["lint".to_owned(), "test".to_owned()],
        greptile: None,
        ..pr()
    };
    let values = values(&pr, "w1-p3");
    assert_eq!(values.number, 1862);
    assert_eq!(values.base, "main");
    assert_eq!(values.agent, "w1-p3");
    assert_eq!(values.failed_checks, "lint, test");
    assert_eq!(values.greptile_score, "unknown");
}

#[test]
fn a_short_wait_still_asks_again_at_its_end() {
    let now = Instant::now();
    assert_eq!(
        next_nap(Some(now + Duration::from_secs(10)), now),
        Some(Duration::from_secs(10))
    );
    assert_eq!(
        next_nap(Some(now + Duration::from_secs(600)), now),
        Some(POLL)
    );
    assert_eq!(next_nap(Some(now), now), None);
    assert_eq!(next_nap(None, now), None);
}
