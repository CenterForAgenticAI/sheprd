//! A CLI request can only open a dialog for the PR and account it resolved.
use crate::{
    control::{
        protocol::{Caller, ErrorCode, Response},
        server::hosts::{
            pr::draft,
            tests::{caller, error_code, window},
        },
    },
    github::Auth,
    i18n::{Localize, fl},
    menu::Page,
    pr_actions::{Error, Target},
    pull_request::{Input, Writes, fixture},
    sidebar::layout_tests::{REPO_KEY, full_draw, press_enter},
};
use gpui::TestAppContext;
use std::time::Instant;

fn input(branch: &str) -> Input {
    Input {
        checkout: None,
        repo_key: Some(REPO_KEY.into()),
        branch: branch.into(),
    }
}

#[gpui::test]
fn draft_requires_deliberate_confirmation_and_uses_the_rail_write_guard(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let pr = fixture().unwrap();
    let target = Target::try_from(&pr).unwrap();
    // Hold the actual write reservation so confirmation cannot contact GitHub.
    let _held = cx.update(|window, cx| {
        let held = Writes::of(cx).borrow_mut().draft(&target).unwrap();
        view.update(cx, |view, cx| {
            view.live.local_daemon_peer = true;
            view.menu.github = Auth::connected_fixture();
            view.menu
                .pr_cache
                .seed(input("develop"), pr, Instant::now());
            let caller = caller(Some("w3"));
            assert!(matches!(
                draft(view, &caller, None, true, window, cx),
                Response::Done { .. }
            ));
            let request = view.menu.pr_draft.as_ref().unwrap();
            assert_eq!(request.target, target);
            assert_eq!(request.account, "fixture-user");
            assert!(request.current(view));
            assert_eq!(
                error_code(&draft(view, &caller, None, true, window, cx)),
                Some(ErrorCode::WindowBusy)
            );
        });
        held
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("pr-draft-confirm").is_some());
    press_enter(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::PrDraft))
    });
    cx.simulate_keystrokes("f6");
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    press_enter(cx);
    view.read_with(cx, |view, _| {
        assert!(view.menu.pr_draft.is_none());
        assert!(view.menu.page.is_none());
        assert_eq!(
            view.flash.as_ref().unwrap().0.text.as_ref(),
            Error::Busy.localize()
        );
    });
}

#[gpui::test]
fn ready_uses_the_exact_url_and_rejects_replaced_credentials(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let mut pr = fixture().unwrap();
    pr.is_draft = true;
    let url = pr.url.clone();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.local_daemon_peer = true;
            view.menu.github = Auth::connected_fixture();
            view.menu
                .pr_cache
                .seed(input("another"), pr, Instant::now());
            let caller = caller(Some("w3"));
            let other = Caller {
                daemon_socket: Some("/tmp/other.sock".into()),
                ..caller.clone()
            };
            assert_eq!(
                error_code(&draft(view, &other, Some(&url), false, window, cx)),
                Some(ErrorCode::WorkspaceNotFound)
            );
            assert!(matches!(
                draft(view, &caller, Some(&url), false, window, cx),
                Response::Done { .. }
            ));
            let request = view.menu.pr_draft.as_ref().unwrap();
            assert!(!request.draft);
            assert!(request.current(view));
            view.menu.github = Auth::connected_fixture();
            assert!(!request.current(view));
        })
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let button = cx.debug_bounds("pr-draft-confirm").unwrap();
    cx.simulate_click(button.center(), Default::default());
    view.read_with(cx, |view, _| {
        assert!(view.menu.pr_draft.is_none());
        assert_eq!(
            view.flash.as_ref().unwrap().0.text.as_ref(),
            fl!("pr-actions-draft-changed")
        );
    });
}

#[gpui::test]
fn no_url_fallback_and_no_write_after_checkout_change_or_escape(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let caller = caller(Some("w3"));
            view.live.local_daemon_peer = true;
            view.menu.github = Auth::connected_fixture();
            let mut pr = fixture().unwrap();
            view.menu
                .pr_cache
                .seed(input("develop"), pr.clone(), Instant::now());
            for (url, code) in [
                (
                    "https://github.com/example/project/pull/9",
                    ErrorCode::NotFound,
                ),
                (
                    "https://example.com/example/project/pull/8",
                    ErrorCode::InvalidUrl,
                ),
            ] {
                assert_eq!(
                    error_code(&draft(view, &caller, Some(url), true, window, cx)),
                    Some(code)
                );
            }
            assert_eq!(
                error_code(&draft(view, &caller, None, false, window, cx)),
                Some(ErrorCode::InvalidRequest)
            );
            assert!(view.menu.page.is_none());
            assert!(matches!(
                draft(view, &caller, None, true, window, cx),
                Response::Done { .. }
            ));
            pr.head_ref_oid = "b".repeat(40);
            view.menu
                .pr_cache
                .seed(input("develop"), pr, Instant::now());
            assert!(!view.menu.pr_draft.as_ref().unwrap().current(view));
        })
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |view, _| {
        assert!(view.menu.page.is_none());
        assert!(view.menu.pr_draft.is_none());
    });
}
