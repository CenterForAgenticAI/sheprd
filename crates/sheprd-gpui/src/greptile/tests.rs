use super::*;
use sheprd_greptile::{FindingKind, FindingStatus, Severity};

#[test]
fn greptile_store_seeds_reads_and_invalidates_insights() {
    let mut store = GreptileStore::default();
    let key = InsightsKey {
        repository: "acme/app".into(),
        pr_numbers: vec![17],
    };
    let finding = Finding {
        id: "sec-1".into(),
        title: "SQL injection in tenant filter".into(),
        body: "Interpolates tenant directly into SQL.".into(),
        severity: Severity::P0,
        kind: FindingKind::Security,
        status: FindingStatus::Open,
        file_path: Some("src/db/query.rs".into()),
        line_start: Some(108),
        line_end: None,
        repository: Some("acme/app".into()),
        pr_number: Some(17),
        url: Some("https://app.greptile.com/security/sec-1".into()),
        suggested_code: Some("sqlx::query(\"...\").bind(tenant)".into()),
        rule: Some("CWE-89".into()),
        created_at: None,
    };
    let insights = ChatInsights {
        repository: "acme/app".into(),
        reviews: Vec::new(),
        review_findings: Vec::new(),
        security_findings: vec![finding.clone()],
        fetched_at: None,
    };

    assert!(!store.is_signed_in());
    let rev0 = store.revision();
    store.seed(key.clone(), insights);
    assert!(store.is_signed_in());
    assert!(store.revision() > rev0);
    assert_eq!(store.get(&key).map(|i| i.security_findings.len()), Some(1));

    let prompt = finding_fix_prompt(&finding);
    assert!(prompt.contains("Greptile Security vulnerability"));
    assert!(prompt.contains("P0"));
    assert!(prompt.contains("src/db/query.rs:108"));
    assert!(prompt.contains("CWE-89"));
    assert!(prompt.contains("<<<GREPTILE_FINDING>>>"));

    let rev1 = store.revision();
    store.invalidate();
    assert!(!store.is_signed_in());
    assert!(store.revision() > rev1);
    assert!(store.get(&key).is_none());
}

#[test]
fn unified_findings_sorts_by_severity_then_security_first() {
    let make = |id: &str, severity: Severity, kind: FindingKind| Finding {
        id: id.into(),
        title: id.into(),
        body: String::new(),
        severity,
        kind,
        status: FindingStatus::Open,
        file_path: None,
        line_start: None,
        line_end: None,
        repository: None,
        pr_number: None,
        url: None,
        suggested_code: None,
        rule: None,
        created_at: None,
    };
    let insights = ChatInsights {
        repository: "acme/app".into(),
        reviews: Vec::new(),
        review_findings: vec![
            make("rev-p2", Severity::P2, FindingKind::Review),
            make("rev-p0", Severity::P0, FindingKind::Review),
            make("rev-p1", Severity::P1, FindingKind::Review),
        ],
        security_findings: vec![
            make("sec-p1", Severity::P1, FindingKind::Security),
            make("sec-p0", Severity::P0, FindingKind::Security),
        ],
        fetched_at: None,
    };

    let ordered: Vec<&str> = unified_findings(&insights)
        .into_iter()
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(ordered, vec!["sec-p0", "rev-p0", "sec-p1", "rev-p1", "rev-p2"]);
}
