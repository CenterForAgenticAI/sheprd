use super::*;

#[gpui::test]
fn popup_close_event_closes_adopted_tab_in_window(cx: &mut gpui::TestAppContext) {
    #[cfg(target_os = "linux")]
    let _embedded = crate::browser::linux::set_embedded_for_test(true);

    let (view, cx) = window(cx);
    draw(cx);

    let (opener, popup_tab) = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let (scope, workspace) = view.browser_key().unwrap();
            let opener = Store::update(cx, |store| {
                store.open(
                    scope.clone(),
                    &workspace,
                    Some(url("https://app.example/")),
                    None,
                )
            })
            .unwrap();
            let popup_tab = Store::update(cx, |store| {
                store.open(
                    scope,
                    &workspace,
                    Some(url("https://auth.example/oauth")),
                    None,
                )
            })
            .unwrap();
            view.show_browser_tab(opener, window, cx);
            view.show_browser_tab(popup_tab, window, cx);
            view.browser.pages.register_test_popup(99, popup_tab);
            view.browser.pages.report_test_popup_close(99);
            (opener, popup_tab)
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_browser(window, cx);
        });
    });

    cx.update(|_, cx| {
        let store = cx.global::<Store>();
        assert!(store.get(opener).is_some(), "opener tab stays open");
        assert!(
            store.get(popup_tab).is_none(),
            "popup tab closes on window.close()"
        );
    });
}

#[gpui::test]
fn new_window_fallback_opens_valid_web_url_and_ignores_disallowed_schemes(
    cx: &mut gpui::TestAppContext,
) {
    #[cfg(target_os = "linux")]
    let _embedded = crate::browser::linux::set_embedded_for_test(true);

    let (view, cx) = window(cx);
    draw(cx);

    let opener = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let (scope, workspace) = view.browser_key().unwrap();
            let opener = Store::update(cx, |store| {
                store.open(scope, &workspace, Some(url("https://app.example/")), None)
            })
            .unwrap();
            view.show_browser_tab(opener, window, cx);
            view.browser
                .pages
                .report_test_new_window(opener, "file:///etc/passwd");
            view.browser
                .pages
                .report_test_new_window(opener, "herdr-preview://localhost/index.html");
            view.browser
                .pages
                .report_test_new_window(opener, "https://oauth.example/authorize");
            opener
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_browser(window, cx);
        });
    });

    cx.update(|_, cx| {
        let ids = view.read(cx).browser_tab_ids(cx);
        assert_eq!(ids.len(), 2, "only the valid https new-window URL opens");
        let opened = ids.into_iter().find(|id| *id != opener).unwrap();
        let tab = cx.global::<Store>().get(opened).unwrap();
        assert_eq!(tab.location, Some(url("https://oauth.example/authorize")));
    });
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn wayland_session_ignores_embedded_popup_events(cx: &mut gpui::TestAppContext) {
    let _wayland = crate::browser::linux::set_embedded_for_test(false);

    let (view, cx) = window(cx);
    draw(cx);

    let tab = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let (scope, workspace) = view.browser_key().unwrap();
            let tab = Store::update(cx, |store| {
                store.open(scope, &workspace, Some(url("https://app.example/")), None)
            })
            .unwrap();
            view.browser.pages.register_test_popup(77, tab);
            view.browser.pages.report_test_popup_close(77);
            tab
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_browser(window, cx);
        });
    });

    cx.update(|_, cx| {
        assert!(
            cx.global::<Store>().get(tab).is_some(),
            "Wayland mode does not run embedded popup adoption/close events"
        );
    });
}
