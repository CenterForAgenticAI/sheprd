//! `[reviews]`: the review services list, the legacy `[greptile]` table and
//! `[features] greptile` key, and writing the list back.
#![cfg(feature = "reviews")]

use super::*;
use sheprd_review::{GREPTILE_ID, ServiceConfig, ServiceKind};

#[test]
fn default_is_greptile_alone_and_on() -> anyhow::Result<()> {
    let config = Config::parse("")?;
    assert!(config.features.review_services);
    assert_eq!(config.reviews, ReviewsConfig::default());
    Ok(())
}

#[test]
fn legacy_greptile_table_and_flag_still_load() -> anyhow::Result<()> {
    let config = Config::parse(
        "[features]\ngreptile = false\n\n[greptile]\napi_url = 'https://greptile.corp.example'\ntenant = 'acme'\nsecurity_findings = false",
    )?;
    assert!(!config.features.review_services);
    assert!(config.unknown_keys.is_empty(), "{:?}", config.unknown_keys);
    let greptile = &config.reviews.services[0];
    assert_eq!(greptile.id, GREPTILE_ID);
    assert_eq!(greptile.resolved_tenant(), Some("acme"));
    assert!(!greptile.security_findings);
    assert_eq!(
        greptile.resolved_api_url()?,
        "https://greptile.corp.example"
    );
    // The new key wins over the old one when a file has both.
    let both = Config::parse("[features]\ngreptile = false\nreview_services = true")?;
    assert!(both.features.review_services);
    Ok(())
}

#[test]
fn reviews_table_wins_over_the_legacy_one() -> anyhow::Result<()> {
    let config = Config::parse(
        "[greptile]\ntenant = 'old'\n\n[[reviews.services]]\nid = 'mine'\nkind = 'self_hosted'\napi_url = 'http://127.0.0.1:8484'",
    )?;
    assert_eq!(config.reviews.services.len(), 1);
    assert_eq!(config.reviews.services[0].id, "mine");
    Ok(())
}

#[test]
fn a_bad_service_fails_the_load() {
    assert!(Config::parse("[[reviews.services]]\nid = 'mine'\nkind = 'custom'").is_err());
    assert!(
        Config::parse(
            "[[reviews.services]]\nid = 'lan'\nkind = 'custom'\napi_url = 'http://10.0.0.5'"
        )
        .is_err()
    );
}

#[test]
fn saving_writes_the_list_and_drops_the_legacy_table() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config-gpui.local.toml");
    fs::write(
        &path,
        "[features]\n# mine\nmcp = true\n\n[greptile]\ntenant = 'acme'\n",
    )?;
    let mut reviews = Config::parse("[greptile]\ntenant = 'acme'")?.reviews;
    let mut mine = ServiceConfig::new("mine", ServiceKind::SelfHosted);
    mine.api_url = Some("http://127.0.0.1:8484".into());
    mine.name = "Home reviewer".into();
    mine.security_findings = false;
    reviews.services.push(mine);
    Config::save_reviews_path(&path, &reviews)?;

    let text = fs::read_to_string(&path)?;
    assert!(!text.contains("[greptile]"), "{text}");
    assert!(!text.contains("[reviews]\n"), "no empty header: {text}");
    assert!(text.contains("# mine"), "{text}");
    assert!(text.contains("mcp = true"), "{text}");
    let reloaded = Config::parse(&text)?;
    assert_eq!(reloaded.reviews, reviews);

    // No services at all stays that way, rather than bringing Greptile back.
    reviews.services.clear();
    Config::save_reviews_path(&path, &reviews)?;
    let reloaded = Config::parse(&fs::read_to_string(&path)?)?;
    assert!(reloaded.reviews.services.is_empty());

    // The default list writes nothing.
    Config::save_reviews_path(&path, &ReviewsConfig::default())?;
    assert!(!fs::read_to_string(&path)?.contains("reviews"));
    Ok(())
}
