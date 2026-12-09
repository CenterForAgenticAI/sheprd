use super::*;

#[gpui::test]
fn the_main_account_offers_the_github_cli_and_a_host_its_own_only(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.github_fixture(false, window, cx);
            assert!(!view.github_actions().contains(&Action::GitHubCli));
            view.menu.github = crate::github::Auth::github_cli_fixture(false);
            assert_eq!(
                view.github_actions(),
                [
                    Action::GitLab,
                    Action::AzureDevOps,
                    Action::GitHubCli,
                    Action::Start,
                    Action::Token,
                    Action::AddEnterprise,
                    Action::Close
                ]
            );
            cx.notify();
        });
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("github-cli").is_some());
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // This computer's CLI is not a saved host's own account.
            view.menu.github = crate::github::Auth::github_cli_fixture(false);
            let account = crate::github::Account::host(&HOST["ssh:".len()..]).unwrap();
            select_host(view, crate::github::Auth::for_account(account));
            assert!(!view.github_actions().contains(&Action::GitHubCli));
            cx.notify();
        });
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("github-cli").is_none());
}

#[gpui::test]
fn a_github_cli_session_says_so_and_how_to_reach_private_repositories(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.github_fixture(false, window, cx);
            view.menu.github = crate::github::Auth::github_cli_fixture(true);
            assert_eq!(
                view.github_actions(),
                [
                    Action::GitLab,
                    Action::AzureDevOps,
                    Action::SignOut,
                    Action::Add,
                    Action::AddEnterprise,
                    Action::Close
                ]
            );
            cx.notify();
        });
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("github-connected").is_some());
    assert!(cx.debug_bounds("github-cli-note").is_some());
    assert!(cx.debug_bounds("github-cli").is_none());
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.menu.github = crate::github::Auth::connected_fixture();
            cx.notify();
        });
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("github-cli-note").is_none());
}

#[gpui::test]
fn a_device_offers_the_github_cli_signed_in_on_it(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.github_fixture(false, window, cx);
            let account = crate::github::Account::host(&HOST["ssh:".len()..]).unwrap();
            select_host(
                view,
                crate::github::Auth::host_github_cli_fixture(account, "me@work", true),
            );
            assert_eq!(
                view.github_actions(),
                [
                    Action::GitLab,
                    Action::AzureDevOps,
                    Action::GitHubCli,
                    Action::Start,
                    Action::Token,
                    Action::AddEnterprise,
                    Action::Close
                ]
            );
            cx.notify();
        });
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("github-cli").is_some());
}

#[gpui::test]
fn a_device_account_learns_the_ssh_target_whose_cli_it_reads(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let account = crate::github::Account::host(&HOST["ssh:".len()..]).unwrap();
            select_host(view, crate::github::Auth::for_account(account));
            assert!(!view.menu.github_hosts[HOST].github_cli_on_host());
            view.sync_github_hosts();
            assert!(view.menu.github_hosts[HOST].github_cli_on_host());
            // The main account's CLI stays this computer's.
            assert!(!view.menu.github.github_cli_on_host());
        });
    });
}

#[gpui::test]
fn a_device_whose_cli_ssh_cannot_read_is_signed_in_from_here(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.github_fixture(false, window, cx);
            let account = crate::github::Account::host(&HOST["ssh:".len()..]).unwrap();
            select_host(
                view,
                crate::github::Auth::host_github_cli_fixture(account, "me@work", false),
            );
            let actions = view.github_actions();
            assert!(actions.contains(&Action::HostLogin));
            assert!(!actions.contains(&Action::GitHubCli));
            // `gh` printed its code: the page shows it, to copy and open.
            view.menu.github_host_login = Some(super::super::HostLogin::fixture(
                HOST,
                b"! One-time code (AB12-CD34) copied to clipboard\n",
            ));
            assert_eq!(
                view.github_actions(),
                [
                    Action::GitLab,
                    Action::AzureDevOps,
                    Action::Copy,
                    Action::Open,
                    Action::CancelHostLogin,
                    Action::Close
                ]
            );
            cx.notify();
        });
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("github-host-login-code").is_some());
    assert!(cx.debug_bounds("github-host-login-cancel").is_some());
    // The device chose the code: the page says to check GitHub names its CLI.
    assert!(cx.debug_bounds("github-host-login-verify").is_some());
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.github_action(Action::CancelHostLogin, window, cx);
            assert!(view.menu.github_host_login.is_none());
            // Closing the menu ends a sign-in as cancelling does.
            view.menu.github_host_login =
                Some(super::super::HostLogin::fixture(HOST, b"starting\n"));
            view.menu.reset();
            assert!(view.menu.github_host_login.is_none());
            // A device without `gh` says so when its sign-in ends.
            view.menu.github_host_login = Some(super::super::HostLogin::fixture(
                HOST,
                b"sheprd-gh-missing\n",
            ));
            view.finish_github_host_login(HOST, Err(sheprd_client::Error::ScriptCancelled), cx);
            assert!(view.menu.github_host_login.is_none());
            let auth = &view.menu.github_hosts[HOST];
            assert!(auth.failed);
            assert_eq!(
                auth.message.as_deref(),
                Some(crate::i18n::fl!("error-github-cli-host-missing").as_str())
            );
        });
    });
}

#[gpui::test]
fn the_page_shows_the_code_as_soon_as_gh_prints_it(cx: &mut TestAppContext) {
    use std::{
        cell::Cell,
        rc::Rc,
        sync::{Arc, Mutex},
        time::Duration,
    };
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    let output = Arc::new(Mutex::new(Vec::new()));
    let notified = Rc::new(Cell::new(0));
    let _observe = cx.update(|_, cx| {
        let notified = notified.clone();
        cx.observe(&view, move |_, _| notified.set(notified.get() + 1))
    });
    let _watch = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.watch_github_host_login_code(output.clone(), cx)
        })
    });
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    let before = notified.get();
    // `gh` prints its code while the SSH command still runs.
    output
        .lock()
        .unwrap()
        .extend_from_slice(b"! First copy your one-time code: WXYZ-0987\n");
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert!(notified.get() > before, "the page redraws with the code");
}
