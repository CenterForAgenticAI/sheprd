use super::*;
use crate::browser::TabId;
use crate::machine::Name;
use gpui::AppContext as _;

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

/// Wrapper root view hosting `SheprdWindow` exactly as Moonframe does.
struct HostedMoonframe {
    main: Entity<SheprdWindow>,
}

impl gpui::Render for HostedMoonframe {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        self.main.clone()
    }
}

fn fixture_with_workspace(
    window: &mut gpui::Window,
    cx: &mut gpui::Context<SheprdWindow>,
) -> SheprdWindow {
    let mut view = fixture_window(window, cx);
    let mut shown = snapshot(40);
    shown.focused_workspace_id = Some("w0".into());
    shown.focused_tab_id = Some("t0".into());
    view.live.snapshot = Some(Arc::new(shown));
    view
}

fn add_hosted_moonframe_window(
    cx: &mut gpui::TestAppContext,
) -> (gpui::WindowHandle<HostedMoonframe>, Entity<SheprdWindow>) {
    let mut main_entity = None;
    let host = cx.add_window(|window, cx| {
        let main = cx.new(|cx| {
            crate::window::main_window::MainWindow::register(window, cx);
            fixture_with_workspace(window, cx)
        });
        main_entity = Some(main.clone());
        HostedMoonframe { main }
    });
    (host, main_entity.unwrap())
}

#[gpui::test]
fn open_machine_in_opens_and_focuses_tab_in_hosted_moonframe_window(cx: &mut gpui::TestAppContext) {
    let (host, main) = add_hosted_moonframe_window(cx);
    let mains = cx.update(|cx| crate::window::main_window::MainWindow::all(cx));
    assert_eq!(mains.len(), 1);
    assert!(matches!(
        mains[0],
        crate::window::main_window::MainWindow::Hosted { .. }
    ));

    let name = Name::try_from("moonframe-open-test".to_owned()).unwrap();
    let source = main.downgrade();
    cx.update(|cx| crate::browser::open_machine_in(&source, name.clone(), cx));
    cx.run_until_parked();

    let (tab_id, shown) = cx.update(|cx| {
        let view = main.read(cx);
        let tab_scope = scope(&view.endpoints[0]);
        let store = cx.global::<Store>();
        let tab = store
            .tabs()
            .find(|tab| {
                tab.scope == tab_scope
                    && tab.workspace_id == "w0"
                    && tab.location == Some(Location::Machine { name: name.clone() })
            })
            .unwrap();
        let shown = view.group_shown(view.group_slots()[0].id, cx);
        (tab.id, shown)
    });
    assert_eq!(shown, crate::browser::groups::Shown::Page(tab_id));

    let mut visual = VisualTestContext::from_window(host.into(), cx);
    draw(&mut visual);
    assert!(visual.debug_bounds("machine-notice").is_some());
}

#[gpui::test]
fn open_machine_in_opens_and_focuses_tab_in_classic_root_window(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let mains = cx.update(|_, cx| crate::window::main_window::MainWindow::all(cx));
    assert_eq!(mains.len(), 1);
    assert!(matches!(
        mains[0],
        crate::window::main_window::MainWindow::Root(_)
    ));

    let name = Name::try_from("classic-open-test".to_owned()).unwrap();
    let source = view.downgrade();
    cx.update(|_, cx| crate::browser::open_machine_in(&source, name.clone(), cx));
    cx.run_until_parked();

    let (tab_id, shown) = cx.update(|_, cx| {
        let view = view.read(cx);
        let tab_scope = scope(&view.endpoints[0]);
        let store = cx.global::<Store>();
        let tab = store
            .tabs()
            .find(|tab| {
                tab.scope == tab_scope
                    && tab.workspace_id == "w0"
                    && tab.location == Some(Location::Machine { name: name.clone() })
            })
            .unwrap();
        let shown = view.group_shown(view.group_slots()[0].id, cx);
        (tab.id, shown)
    });
    assert_eq!(shown, crate::browser::groups::Shown::Page(tab_id));

    draw(cx);
    assert!(cx.debug_bounds("machine-notice").is_some());
}

#[gpui::test]
fn open_machine_in_falls_back_to_remaining_window_when_source_closed(
    cx: &mut gpui::TestAppContext,
) {
    let (fallback_host, fallback_main) = add_hosted_moonframe_window(cx);
    let (closing_host, closing_main) = add_hosted_moonframe_window(cx);
    let closed_source = closing_main.downgrade();
    drop(closing_main);

    cx.update(|cx| {
        closing_host
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    });
    cx.run_until_parked();
    assert!(closed_source.upgrade().is_none());
    assert_eq!(
        cx.update(|cx| crate::window::main_window::MainWindow::all(cx).len()),
        1
    );

    let name = Name::try_from("fallback-open-test".to_owned()).unwrap();
    cx.update(|cx| crate::browser::open_machine_in(&closed_source, name.clone(), cx));
    cx.run_until_parked();

    let (tab_id, shown) = cx.update(|cx| {
        let view = fallback_main.read(cx);
        let tab_scope = scope(&view.endpoints[0]);
        let store = cx.global::<Store>();
        let tab = store
            .tabs()
            .find(|tab| {
                tab.scope == tab_scope
                    && tab.workspace_id == "w0"
                    && tab.location == Some(Location::Machine { name: name.clone() })
            })
            .unwrap();
        let shown = view.group_shown(view.group_slots()[0].id, cx);
        (tab.id, shown)
    });
    assert_eq!(shown, crate::browser::groups::Shown::Page(tab_id));

    let mut visual = VisualTestContext::from_window(fallback_host.into(), cx);
    draw(&mut visual);
    assert!(visual.debug_bounds("machine-notice").is_some());
}
