use super::*;
use crate::browser::TabId;
use crate::machine::Name;

fn restored_machine<'a>(
    cx: &'a mut gpui::TestAppContext,
    remote: bool,
    name: &str,
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext, TabId) {
    let (view, cx) = window(cx);
    if remote {
        cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Ssh {
                    target: "dev@build".into(),
                    session: "default".into(),
                };
            });
        });
    }
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    assert_eq!(tab_scope.is_local(), !remote);
    let location = Location::Machine {
        name: Name::try_from(name.to_owned()).unwrap(),
    };
    let id = cx.update(|_, cx| {
        Store::update(cx, |store| {
            store.open(tab_scope, "w0", Some(location), None)
        })
        .unwrap()
    });
    let pick = format!(
        r#"{{"kind":"page","id":{}}}"#,
        serde_json::to_string(&id).unwrap()
    );
    let saved =
        format!(r#"{{"groups":[{{"pick":{pick},"share":1.0,"tabs":[{pick}]}}],"active":0}}"#);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let key = view.browser_key().unwrap();
            view.browser.layouts.remove(&key);
            view.browser
                .saved
                .insert(key, serde_json::from_str(&saved).unwrap());
        })
    });
    draw(cx);
    (view, cx, id)
}

#[gpui::test]
fn a_restored_local_machine_tab_renders_cleanly_without_spurious_pages(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, id) = restored_machine(cx, false, "restored-linux-test");
    assert!(cx.debug_bounds("machine-notice").is_some());
    assert!(cx.debug_bounds("machine-start").is_some());

    cx.update(|window, cx| view.update(cx, |view, cx| view.poll_browser(window, cx)));
    cx.run_until_parked();
    draw(cx);

    #[cfg(target_os = "linux")]
    {
        view.read_with(cx, |view, _| {
            assert!(!view.browser.pages.contains(id));
            assert!(!view.browser.pages.is_building(id));
            assert!(!view.browser.failed.contains_key(&id));
        });
        assert!(cx.debug_bounds("machine-start").is_some());
    }
    #[cfg(target_os = "macos")]
    view.read_with(cx, |view, _| {
        assert!(
            view.browser.pages.contains(id)
                || view.browser.pages.is_building(id)
                || view.browser.failed.contains_key(&id)
        );
    });
}

#[gpui::test]
fn a_restored_machine_tab_of_another_host_shows_notice_without_start_button(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, id) = restored_machine(cx, true, "remote-host-machine");
    let shown = cx.update(|_, cx| {
        let view = view.read(cx);
        view.group_shown(view.group_slots()[0].id, cx)
    });
    assert_eq!(shown, crate::browser::groups::Shown::Page(id));
    assert!(cx.debug_bounds("machine-notice").is_some());
    assert!(cx.debug_bounds("machine-start").is_none());
}
