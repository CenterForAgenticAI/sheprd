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

/// Each tab holds one line, its icon beside its name, so it is no taller than
/// that line and its padding.
#[gpui::test]
fn provider_tabs_are_one_line_tall(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update(cx, |view, cx| {
        view.section = Section::Providers;
        cx.notify();
    });
    cx.simulate_resize(size(px(960.), px(1200.)));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    for selector in [
        "providers-tab-github",
        "providers-tab-gitlab",
        "providers-tab-azure-devops",
    ] {
        let bounds = cx.debug_bounds(selector).unwrap();
        assert!(bounds.size.height < px(40.), "{selector}: {bounds:?}");
    }
}
