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

fn publish(json: serde_json::Value) -> Result<WorktreeReviewReport, ReviewError> {
    serde_json::from_value::<ReviewReportInput>(json)
        .unwrap()
        .into_report(1_700_000_000)
}

#[test]
fn a_published_report_fills_in_what_its_author_left_out() {
    let report = publish(serde_json::json!({
        "id": "security-review",
        "findings": [
            { "title": "No id" },
            { "id": "f-1", "title": "Takes f-1", "severity": "critical", "kind": "Review",
              "status": "resolved", "file": "src/db.rs", "line": 42, "description": "Why",
              "created_at": 5 },
        ],
    }))
    .unwrap();
    assert_eq!(report.name, "Security review");
    assert_eq!(report.updated_at, Some(1_700_000_000));
    let [first, second] = report.findings.as_slice() else {
        panic!("expected two findings");
    };
    // The given `f-1` keeps its id, so the generated one moves on.
    assert_eq!((first.id.as_str(), second.id.as_str()), ("f-2", "f-1"));
    assert_eq!(first.severity, ReviewSeverity::P1);
    assert_eq!(first.kind, ReviewKind::Security);
    assert_eq!(first.created_at, Some(1_700_000_000));
    assert_eq!(second.severity, ReviewSeverity::P0);
    assert_eq!(second.kind, ReviewKind::Review);
    assert_eq!(second.status, ReviewStatus::Resolved);
    assert_eq!(second.file_path.as_deref(), Some("src/db.rs"));
    assert_eq!(second.line_start, Some(42));
    assert_eq!(second.body, "Why");
    assert_eq!(second.created_at, Some(5));

    // What `chat review list --json` prints can be published again unchanged.
    let again = publish(serde_json::to_value(&report).unwrap()).unwrap();
    assert_eq!(again, report);
}

#[test]
fn a_mistake_in_a_published_report_is_named() {
    for (finding, message) in [
        (
            serde_json::json!({ "title": "A", "severity": "blocker" }),
            "finding 1: unknown severity `blocker`",
        ),
        (
            serde_json::json!({ "title": "A", "status": "done" }),
            "finding 1: unknown status `done`",
        ),
        (
            serde_json::json!({ "title": "A", "kind": "style" }),
            "finding 1: unknown kind `style`",
        ),
        (
            serde_json::json!({ "title": "A", "id": "src/db.rs:42" }),
            "finding 1: review id `src/db.rs:42` must be 1..=64 ASCII letters, digits, `-`, or `_`",
        ),
    ] {
        let error = publish(serde_json::json!({ "findings": [finding] })).unwrap_err();
        assert_eq!(error.to_string(), message);
    }
    for lines in [
        serde_json::json!({ "title": "A", "line_start": 0 }),
        serde_json::json!({ "title": "A", "line_end": 4 }),
        serde_json::json!({ "title": "A", "line_start": 9, "line_end": 4 }),
    ] {
        let error = publish(serde_json::json!({ "findings": [lines] })).unwrap_err();
        assert!(matches!(
            error,
            ReviewError::Finding { number: 1, source } if *source == ReviewError::InvalidLines
        ));
    }
    let misspelled = serde_json::json!({ "findings": [{ "title": "A", "sevrity": "high" }] });
    assert!(serde_json::from_value::<ReviewReportInput>(misspelled).is_err());
}

#[test]
fn cleaned_text_is_cut_by_characters_without_a_trailing_space() {
    let mut report = sample_report("code-review");
    report.name = format!("  {} b", "é".repeat(63));
    report.findings[0].body = "é".repeat(3000);
    report.sanitize();
    assert_eq!(report.name, "é".repeat(63));
    assert_eq!(report.findings[0].body.chars().count(), 2048);
    assert!(report.validate().is_ok());
}
