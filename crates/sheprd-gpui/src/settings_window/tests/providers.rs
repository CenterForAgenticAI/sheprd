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

/// A Providers page over a window the test keeps alive.
fn providers_page(
    cx: &mut TestAppContext,
) -> (
    Entity<SheprdWindow>,
    Entity<SettingsWindow>,
    &mut VisualTestContext,
) {
    let (source, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    let weak = source.downgrade();
    let (view, cx) = cx.add_window_view(|_, cx| SettingsWindow::new(weak, cx));
    cx.simulate_resize(size(px(960.), px(1200.)));
    view.update(cx, |view, cx| {
        view.section = Section::Providers;
        view.open_providers(cx);
        cx.notify();
    });
    (source, view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

/// The accounts' allowance and the one update checks spend are apart: either
/// can be refused while the other has room.
#[gpui::test]
fn github_tab_shows_rate_limits_and_follows_them(cx: &mut TestAppContext) {
    let (source, view, cx) = providers_page(cx);
    draw(cx);
    assert!(cx.debug_bounds("github-limit-fixture-user").is_none());

    // The account signs in and is limited: the page follows its window.
    source.update(cx, |source, cx| {
        source.menu.github = crate::github::Auth::connected_fixture();
        source.menu.github.seed_quota(sheprd_github::quota::Quota {
            limit: 5000,
            used: 5000,
            remaining: 0,
            reset: Some(chrono::Utc::now() + chrono::TimeDelta::minutes(12)),
        });
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("github-limit-fixture-user").is_some());
    view.update(cx, |view, cx| {
        let limits = &mut view.providers.github.limits;
        assert_eq!(limits.accounts[0].retry_after_seconds, Some(12 * 60));
        assert_eq!(limits.accounts[0].quota.unwrap().used, 5000);
        limits.anonymous = Some(sheprd_updater::AnonymousQuota {
            limit: 60,
            remaining: 0,
            reset: chrono::Utc::now() + chrono::TimeDelta::minutes(4),
            blocked: true,
        });
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("github-limit-anonymous").is_some());
}

/// Unused sign-ins are named and signed out only on a second click; the main
/// account and any in use stay.
#[gpui::test]
fn unused_sign_ins_are_signed_out_once_confirmed(cx: &mut TestAppContext) {
    use crate::{github::Auth, menu::SignIn};
    let (source, view, cx) = providers_page(cx);
    let long_ago = std::time::Instant::now()
        .checked_sub(sheprd_github::idle::UNUSED_AFTER)
        .unwrap();
    let account = |id: &str, since| {
        let mut auth = Auth::connected_fixture();
        auth.profile.as_mut().unwrap().token = Arc::new(id.into());
        auth.seed_unused(since);
        crate::menu::AdditionalAccount {
            id: id.into(),
            server: sheprd_github::Server::GitHub,
            owners: Vec::new(),
            auth,
        }
    };
    source.update(cx, |source, cx| {
        source.menu.github = Auth::connected_fixture();
        source.menu.github.seed_unused(long_ago);
        source.menu.github_accounts = vec![
            account("unused-old", long_ago),
            account("unused-new", std::time::Instant::now()),
        ];
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("github-unused-sign-ins").is_some());
    let connected = |source: &SheprdWindow| {
        let accounts = &source.menu.github_accounts;
        (
            source.menu.github.connected(),
            accounts[0].auth.connected(),
            accounts[1].auth.connected(),
        )
    };
    view.update(cx, |view, cx| {
        let unused = &view.providers.github.limits.unused;
        assert_eq!(unused.len(), 1);
        assert_eq!(unused[0].sign_in, SignIn::Account("unused-old".into()));
        view.sign_out_unused(cx);
    });
    assert_eq!(
        source.read_with(cx, |s, _| connected(s)),
        (true, true, true)
    );
    view.update(cx, |view, cx| view.sign_out_unused(cx));
    assert_eq!(
        source.read_with(cx, |s, _| connected(s)),
        (true, false, true)
    );
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("github-unused-sign-ins").is_none());
}
