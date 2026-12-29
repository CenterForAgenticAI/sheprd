use super::*;

fn key(source: Source, server: Option<&str>, repo: Repo) -> Option<RepoKey> {
    Some(RepoKey {
        source,
        server: server.map(str::to_owned),
        repo,
    })
}

fn json(body: &str) -> Option<RepoKey> {
    extract_repository(body.as_bytes(), false)
}

#[test]
fn reads_the_repository_each_service_sends() {
    let name = |name: &str| Repo::Name(name.to_owned());
    // GitHub, Gitea and Forgejo.
    assert_eq!(
        json(
            r#"{"repository":{"id":42,"full_name":"Org/App","owner":{"id":7,"html_url":"https://other"},"html_url":"https://GitHub.com/Org/App"}}"#
        ),
        key(Source::Repository, Some("github.com"), Repo::Id(42))
    );
    // GitLab, whose `repository` identifies nothing.
    assert_eq!(
        json(
            r#"{"project":{"id":42,"path_with_namespace":"Group/Sub/Proj","web_url":"https://git.example:8443/group/sub/proj"},"repository":{"name":"Proj","homepage":"https://git.example"}}"#
        ),
        key(Source::Project, Some("git.example:8443"), Repo::Id(42))
    );
    // Bitbucket.
    assert_eq!(
        json(r#"{"repository":{"uuid":"{AB-12}","full_name":"Team/Repo"}}"#),
        key(Source::Repository, None, Repo::Uuid("{ab-12}".to_owned()))
    );
    // Anything else, by name.
    assert_eq!(
        json(r#"{"repository":{"id":"text","full_name":"Team/Repo"}}"#),
        key(Source::Repository, None, name("team/repo"))
    );
    assert_eq!(
        extract_repository(
            b"other=1&payload=%7B%22repository%22%3A%7B%22full_name%22%3A%22Org%2FApp%22%7D%7D",
            true
        ),
        key(Source::Repository, None, name("org/app"))
    );
}

#[test]
fn a_body_that_names_no_repository_is_not_an_error() {
    for body in [
        r#"{"zen":"keep it logically awesome"}"#,
        r#"{"repository":null}"#,
        r#"{"repository":["a"],"project":-1.5}"#,
        r#"{"repository":{"id":-1,"full_name":{"a":[1]},"html_url":"no address"}}"#,
        r#"["not","an","object"]"#,
        "not json",
    ] {
        assert_eq!(json(body), None, "{body}");
    }
    let huge = format!(r#"{{"repository":{{"full_name":"{}"}}}}"#, "a".repeat(300));
    assert_eq!(json(&huge), None);
}

#[test]
fn services_do_not_share_repositories_and_a_rename_is_not_a_new_one() {
    let webhooks = Webhooks::default();
    let hash = |body: &str| webhooks.hash_repository(body.as_bytes(), false);
    let github = hash(
        r#"{"repository":{"id":1,"full_name":"org/app","html_url":"https://github.com/org/app"}}"#,
    );
    assert!(github.is_some());
    for other in [
        r#"{"project":{"id":1,"path_with_namespace":"org/app","web_url":"https://gitlab.com/org/app"}}"#,
        r#"{"repository":{"id":1,"full_name":"org/app","html_url":"https://github.example/org/app"}}"#,
        r#"{"repository":{"id":2,"full_name":"org/app","html_url":"https://github.com/org/app"}}"#,
    ] {
        assert_ne!(github, hash(other), "{other}");
    }
    // Without an address, the service still tells them apart.
    assert_ne!(
        hash(r#"{"repository":{"full_name":"org/app"}}"#),
        hash(r#"{"project":{"path_with_namespace":"org/app"}}"#)
    );
    assert_eq!(
        github,
        hash(
            r#"{"repository":{"id":1,"full_name":"new/name","html_url":"https://github.com/new/name"}}"#
        )
    );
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
