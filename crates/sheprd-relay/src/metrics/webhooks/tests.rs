use super::*;

#[test]
fn extracts_github_gitlab_id_and_form_repositories() {
    assert_eq!(
        extract_repository(br#"{"repository":{"id":42,"full_name":"Org/App"}}"#, false),
        Some(RepoKey::Name("org/app".to_owned()))
    );
    assert_eq!(
        extract_repository(
            br#"{"repository":{"id":"uuid-string","full_name":"Team/Repo"}}"#,
            false
        ),
        Some(RepoKey::Name("team/repo".to_owned()))
    );
    assert_eq!(
        extract_repository(br#"{"repository":{"id":99}}"#, false),
        Some(RepoKey::Id(99))
    );
    assert_eq!(
        extract_repository(
            br#"{"project":{"path_with_namespace":"Group/Sub/Proj"}}"#,
            false
        ),
        Some(RepoKey::Name("group/sub/proj".to_owned()))
    );
    assert_eq!(
        extract_repository(
            b"other=1&payload=%7B%22repository%22%3A%7B%22full_name%22%3A%22Org%2FApp%22%7D%7D",
            true
        ),
        Some(RepoKey::Name("org/app".to_owned()))
    );
    assert_eq!(
        extract_repository(br#"{"zen":"keep it logically awesome"}"#, false),
        None
    );
    assert_eq!(extract_repository(br#"{"repository":null}"#, false), None);
    assert_eq!(extract_repository(br#"["not","an","object"]"#, false), None);
    assert_eq!(extract_repository(b"not json", false), None);
    let huge = format!(r#"{{"repository":{{"full_name":"{}"}}}}"#, "a".repeat(300));
    assert_eq!(extract_repository(huge.as_bytes(), false), None);
}

#[test]
fn distinct_tracks_total_windows_and_bounded_eviction() {
    let mut distinct = Distinct::default();
    distinct.record_with_cap(1, 0, 2);
    distinct.record_with_cap(2, 10, 2);
    // Full with fresh entries: newcomer is skipped rather than growing past cap.
    distinct.record_with_cap(3, 20, 2);
    assert_eq!(
        distinct.counts(20),
        DistinctCounts {
            total: 2,
            active_day: 2,
            active_week: 2,
        }
    );
    // After 24h, entries leave the 24h window but stay in 7d and total.
    assert_eq!(
        distinct.counts(DAY_S + 10),
        DistinctCounts {
            total: 2,
            active_day: 0,
            active_week: 2,
        }
    );
    // After 7d, sweeping frees recent slots for newcomers while total stays capped.
    distinct.record_with_cap(3, WEEK_S + 5, 2);
    assert_eq!(
        distinct.counts(WEEK_S + 5),
        DistinctCounts {
            total: 2,
            active_day: 1,
            active_week: 2,
        }
    );
}

#[test]
fn debug_never_exposes_routes_or_repositories() {
    let webhooks = Webhooks::default();
    let route = RouteId::from_bytes([9; 32]);
    let repo = webhooks.hash_repository(br#"{"repository":{"full_name":"secret/repo"}}"#, false);
    webhooks.record_at(&route, repo, 0);
    let debug = format!("{webhooks:?}");
    assert!(!debug.contains(&route.to_string()));
    assert!(!debug.contains("secret/repo"));
    assert!(debug.contains("forwarded: 1"));
    assert!(debug.contains("hosts: 1"));
    assert!(debug.contains("repositories: 1"));
}
