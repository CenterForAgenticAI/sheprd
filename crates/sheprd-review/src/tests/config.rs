//! `[reviews]` services: defaults, the legacy `[greptile]` table, id and URL
//! checks, and what `tools/list` says a server offers.

use crate::{
    Capabilities, Error, GREPTILE_ID, LegacyGreptileConfig, ReviewsConfig, ServiceConfig,
    ServiceKind,
};

#[test]
fn default_is_greptile_alone() {
    let config = ReviewsConfig::default();
    assert_eq!(config.services.len(), 1);
    let greptile = &config.services[0];
    assert_eq!(greptile.id, GREPTILE_ID);
    assert_eq!(greptile.display_name(), "Greptile");
    assert_eq!(
        greptile.resolved_api_url().unwrap(),
        "https://api.greptile.com"
    );
    assert!(!greptile.is_custom_server());
    config.check().unwrap();
}

#[test]
fn legacy_greptile_table_becomes_one_service() {
    let legacy: LegacyGreptileConfig = toml::from_str(
        "api_url = 'https://greptile.corp.example'\ntenant = 'acme'\nsecurity_findings = false\nallow_plaintext_credentials = true",
    )
    .unwrap();
    let reviews = legacy.into_reviews();
    assert!(reviews.allow_plaintext_credentials);
    let service = &reviews.services[0];
    assert_eq!(service.id, GREPTILE_ID);
    assert_eq!(service.kind, ServiceKind::Greptile);
    assert_eq!(service.resolved_tenant(), Some("acme"));
    assert!(!service.security_findings);
    assert!(service.is_custom_server());
}

#[test]
fn services_parse_and_check() {
    let config: ReviewsConfig = toml::from_str(
        r#"
        [[services]]
        id = "greptile"
        kind = "greptile"

        [[services]]
        id = "self-hosted"
        kind = "self_hosted"
        api_url = "http://127.0.0.1:8484"
        "#,
    )
    .unwrap();
    config.check().unwrap();
    let mine = config.service("self-hosted").unwrap();
    assert_eq!(mine.display_name(), "Sheprd Reviewer");
    assert_eq!(mine.short_tag(), "SR");
    assert!(mine.is_custom_server());
    assert_eq!(config.free_id(ServiceKind::SelfHosted), "self-hosted-2");
    assert_eq!(config.free_id(ServiceKind::Custom), "custom");
}

#[test]
fn check_refuses_bad_ids_duplicates_and_missing_urls() {
    let mut config = ReviewsConfig::default();
    config
        .services
        .push(ServiceConfig::new("Bad Id", ServiceKind::Custom));
    assert!(matches!(config.check(), Err(Error::InvalidServiceId(_))));

    let mut config = ReviewsConfig::default();
    config.services.push(ServiceConfig::default());
    assert!(matches!(config.check(), Err(Error::DuplicateServiceId(_))));

    let mut config = ReviewsConfig::default();
    config
        .services
        .push(ServiceConfig::new("custom", ServiceKind::Custom));
    assert!(matches!(config.check(), Err(Error::MissingApiUrl(_))));
    // A switched-off service may wait for its URL.
    config.services[1].enabled = false;
    config.check().unwrap();

    let mut config = ReviewsConfig::default();
    let mut plain = ServiceConfig::new("lan", ServiceKind::Custom);
    plain.api_url = Some("http://10.0.0.5:8484".into());
    config.services.push(plain);
    assert!(matches!(config.check(), Err(Error::InvalidApiUrl)));
}

#[test]
fn capabilities_follow_listed_tools() {
    let tools = ["get_me", "get_merge_request", "list_merge_request_comments"];
    let caps = Capabilities::from_tools(&tools);
    assert!(caps.account && caps.findings);
    assert!(!caps.reviews && !caps.security);
    assert_eq!(caps.search_comments, None);
    assert_eq!(
        Capabilities::missing(&tools, crate::capabilities::TIER_REVIEWS),
        [
            "trigger_code_review",
            "list_code_reviews",
            "get_code_review"
        ]
    );
    let neutral = Capabilities::from_tools(&["search_review_comments", "search_greptile_comments"]);
    assert_eq!(neutral.search_comments, Some("search_review_comments"));
    assert!(Capabilities::assumed().reviews);
}
