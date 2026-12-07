use super::*;
use crate::browser::TabId;
use crate::machine::Name;

fn restored_local_machine<'a>(
    cx: &'a mut gpui::TestAppContext,
    name: &str,
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext, TabId) {
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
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
    let (view, cx, id) = restored_local_machine(cx, "restored-linux-test");
    assert!(cx.debug_bounds("machine-start").is_some());

    cx.update(|window, cx| view.update(cx, |view, cx| view.poll_browser(window, cx)));
    cx.run_until_parked();
    draw(cx);

    #[cfg(target_os = "linux")]
    view.read_with(cx, |view, _| {
        assert!(!view.browser.pages.contains(id));
        assert!(!view.browser.pages.is_building(id));
        assert!(!view.browser.failed.contains_key(&id));
    });
    #[cfg(target_os = "macos")]
    let _ = id;
    assert!(cx.debug_bounds("machine-start").is_some());
}

#[gpui::test]
fn a_restored_machine_tab_of_another_host_offers_no_start_button(cx: &mut gpui::TestAppContext) {
    let remote_scope = crate::browser::Scope::endpoint("ssh-host");
    let (view, cx) = window(cx);
    let id = cx.update(|_, cx| {
        let location = Some(Location::Machine {
            name: Name::try_from("remote-host-machine".to_owned()).unwrap(),
        });
        Store::update(cx, |store| store.open(remote_scope, "w0", location, None)).unwrap()
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.show_browser_tab(id, window, cx));
    });
    draw(cx);
    assert!(cx.debug_bounds("machine-start").is_none());
}
