use super::*;
use crate::worktree_reviews::{self, StoreError};

fn sample_finding(id: &str) -> WorktreeReviewFinding {
    WorktreeReviewFinding {
        id: id.to_owned(),
        title: format!("Finding {id}"),
        body: "Detailed explanation".to_owned(),
        severity: ReviewSeverity::P1,
        kind: ReviewKind::Review,
        status: ReviewStatus::Open,
        file_path: Some("src/lib.rs".to_owned()),
        line_start: Some(42),
        line_end: Some(45),
        rule: Some("clippy::unwrap_used".to_owned()),
        suggested_code: Some("value.ok_or(Error::Missing)?".to_owned()),
        created_at: Some(1_700_000_000),
    }
}

fn sample_report(id: &str) -> WorktreeReviewReport {
    WorktreeReviewReport {
        id: id.to_owned(),
        name: "Review agent".to_owned(),
        tag: None,
        summary: Some("1 high finding".to_owned()),
        findings: vec![sample_finding("f-1")],
        updated_at: Some(1_700_000_000),
    }
}

#[test]
fn worktree_reviews_persist_update_status_and_remove() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("worktree-reviews");
    let wt = tmp.path().join("repo");
    std::fs::create_dir_all(&wt).unwrap();

    assert!(worktree_reviews::list_in(&base, &wt).unwrap().is_empty());
    let fp0 = worktree_reviews::fingerprint_in(&base, &wt);

    let report = sample_report("code-review");
    worktree_reviews::upsert_in(&base, &wt, &report).unwrap();
    let fp1 = worktree_reviews::fingerprint_in(&base, &wt);
    assert_ne!(fp0, fp1);

    let listed = worktree_reviews::list_in(&base, &wt).unwrap();
    assert_eq!(listed, vec![report]);

    let updated = worktree_reviews::set_finding_status_in(
        &base,
        &wt,
        "code-review",
        "f-1",
        ReviewStatus::Resolved,
        Some(1_700_000_123),
    )
    .unwrap();
    assert!(updated);
    let listed = worktree_reviews::list_in(&base, &wt).unwrap();
    assert_eq!(listed[0].findings[0].status, ReviewStatus::Resolved);
    assert_eq!(listed[0].updated_at, Some(1_700_000_123));

    assert!(worktree_reviews::remove_in(&base, &wt, "code-review").unwrap());
    assert!(worktree_reviews::list_in(&base, &wt).unwrap().is_empty());
}

#[test]
fn worktree_reviews_enforces_limits_and_sanitization() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("worktree-reviews");
    let wt = tmp.path().join("repo");
    std::fs::create_dir_all(&wt).unwrap();

    for i in 0..MAX_WORKTREE_REVIEW_REPORTS {
        worktree_reviews::upsert_in(&base, &wt, &sample_report(&format!("r-{i}"))).unwrap();
    }
    let overflow = worktree_reviews::upsert_in(&base, &wt, &sample_report("overflow"));
    assert!(matches!(overflow, Err(StoreError::Limit)));

    let mut dirty = sample_report("dirty");
    dirty.name = "Review\u{202E} agent\x07".to_owned();
    dirty.findings[0].title = "Bad\n title\u{202E}".to_owned();
    assert!(dirty.validate().is_err());
    dirty.sanitize();
    assert!(dirty.validate().is_ok());
    assert_eq!(dirty.name, "Review agent");
    assert_eq!(dirty.findings[0].title, "Bad title");
    assert_eq!(dirty.short_tag(), "RA");
}

#[test]
fn transcript_applies_worktree_reviews_change_and_rejects_overflow() {
    let mut transcript = Transcript::default();
    let reports = vec![sample_report("code-review")];
    transcript
        .apply(&Change::WorktreeReviews {
            reports: reports.clone(),
        })
        .unwrap();
    assert_eq!(transcript.worktree_reviews, reports);

    let too_many: Vec<_> = (0..=MAX_WORKTREE_REVIEW_REPORTS)
        .map(|i| sample_report(&format!("r-{i}")))
        .collect();
    assert!(
        transcript
            .apply(&Change::WorktreeReviews { reports: too_many })
            .is_err()
    );
}
