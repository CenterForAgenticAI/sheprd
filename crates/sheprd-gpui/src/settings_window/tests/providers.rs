//! Settings > Providers exposes GitHub, GitLab, Azure DevOps, and (when the
//! `greptile` feature is built and enabled) Greptile in one top-level pane.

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
    #[cfg(feature = "greptile")]
    {
        assert!(config.features.greptile);
        assert!(tabs.contains(&ProviderTab::Greptile));
        assert!(
            catalog::search("greptile")
                .iter()
                .any(|&i| catalog::CATALOG[i].id == "providers-tab-greptile")
        );

        let mut off = Config::default();
        off.features.greptile = false;
        assert!(!ProviderTab::visible(&off).contains(&ProviderTab::Greptile));
    }
}
