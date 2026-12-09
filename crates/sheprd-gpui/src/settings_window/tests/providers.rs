//! Settings > Providers exposes GitHub, GitLab, Azure DevOps, and (when the
//! `reviews` feature is built and enabled) Review services in one top-level
//! pane.

use super::*;
use crate::settings_window::providers::ProviderTab;

#[test]
fn providers_pane_is_top_level_and_lists_all_supported_providers() {
    assert_eq!(Section::Providers.pane(), Pane::Providers);
    assert!(Section::Providers.is_pane_root());
    assert!(Pane::ALL.contains(&Pane::Providers));
    assert_eq!(Section::Providers.name(), "providers");

    let config = Config::default();
    let tabs = ProviderTab::visible(&config);
    assert!(tabs.contains(&ProviderTab::GitHub));
    assert!(tabs.contains(&ProviderTab::GitLab));
    assert!(tabs.contains(&ProviderTab::AzureDevOps));
    assert!(
        catalog::search("gitlab")
            .iter()
            .any(|&i| catalog::CATALOG[i].id == "providers-tab-gitlab")
    );
    #[cfg(feature = "reviews")]
    {
        assert!(config.features.review_services);
        assert!(tabs.contains(&ProviderTab::Reviews));
        // Found by what it is, and by the service most people know.
        for query in ["review services", "greptile", "self-hosted"] {
            assert!(
                catalog::search(query)
                    .iter()
                    .any(|&i| catalog::CATALOG[i].id == "providers-tab-reviews"),
                "{query}"
            );
        }

        let mut off = Config::default();
        off.features.review_services = false;
        assert!(!ProviderTab::visible(&off).contains(&ProviderTab::Reviews));
    }
}
