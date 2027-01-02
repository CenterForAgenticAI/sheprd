//! A herdr-core tab comes back as it was left: the pane in use and the
//! zoomed pane are saved with its layout.

use crate::{
    browser::Location,
    core_terminals::{
        Host, TabPanes,
        panes::{Axis, Panes},
    },
};
use sheprd_backend::TerminalId;

fn id(name: &str) -> TerminalId {
    TerminalId::new(name).unwrap()
}

fn split() -> Panes {
    let mut panes = Panes::single(id("t1"));
    panes.split(&id("t1"), Axis::Row, id("t2")).unwrap();
    panes
}

#[test]
fn the_pane_in_use_and_the_zoom_save_and_come_back() {
    let mut shown = TabPanes::new(Host::Local, split(), false);
    shown.active = id("t2");
    shown.set_zoom(Some(id("t2")));
    let location = shown.location();
    let saved = serde_json::to_string(&location).unwrap();
    let read: Location = serde_json::from_str(&saved).unwrap();
    assert_eq!(read, location);
    let restored = TabPanes::restore(Host::Local, &read).unwrap();
    assert_eq!(restored.active, id("t2"));
    assert_eq!(restored.zoomed, Some(id("t2")));
    // Already zoomed as the window opens, not growing.
    let now = crate::motion::now();
    assert!(restored.zoom.is_open() && !restored.zoom.moving(now));
    assert_eq!(restored.zoom_at(now).map(|(pane, _)| pane), Some(&id("t2")));
}

#[test]
fn an_unzoomed_tab_saves_no_zoom() {
    let mut shown = TabPanes::new(Host::Local, split(), false);
    shown.set_zoom(Some(id("t1")));
    shown.set_zoom(None);
    let Location::CoreTerminal { zoomed, .. } = shown.location() else {
        panic!("a terminal tab");
    };
    assert_eq!(zoomed, None);
}

fn saved(panes: Panes, active: Option<&str>, zoomed: Option<&str>) -> Location {
    let Location::CoreTerminal {
        panes,
        observe,
        name,
        names,
        ..
    } = Location::core_terminal(panes, false)
    else {
        unreachable!();
    };
    Location::CoreTerminal {
        panes,
        observe,
        active: active.map(id),
        zoomed: zoomed.map(id),
        name,
        names,
    }
}

#[test]
fn panes_the_layout_no_longer_holds_are_ignored() {
    let restored = TabPanes::restore(Host::Local, &saved(split(), Some("t9"), Some("t9"))).unwrap();
    assert_eq!(restored.active, id("t1"));
    assert!(!restored.zoom.is_open());
    // One pane has nothing to zoom over.
    let single = TabPanes::restore(
        Host::Local,
        &saved(Panes::single(id("t1")), None, Some("t1")),
    )
    .unwrap();
    assert!(!single.zoom.is_open());
}

#[test]
fn names_save_and_come_back_for_panes_still_there() {
    let mut shown = TabPanes::new(Host::Local, split(), false);
    shown.name = Some("build".into());
    shown.names.insert(id("t2"), "tests".into());
    shown.names.insert(id("t9"), "gone".into());
    let location = shown.location();
    let read: Location = serde_json::from_str(&serde_json::to_string(&location).unwrap()).unwrap();
    let restored = TabPanes::restore(Host::Local, &read).unwrap();
    assert_eq!(restored.name.as_deref(), Some("build"));
    assert_eq!(restored.names.len(), 1);
    assert_eq!(restored.names[&id("t2")], "tests");
}

#[test]
fn a_tab_saved_without_them_starts_on_its_first_pane() {
    let saved = r#"{"kind":"core_terminal","panes":{"axis":"row","first":"t1","second":"t2"}}"#;
    let restored = TabPanes::restore(Host::Local, &serde_json::from_str(saved).unwrap()).unwrap();
    assert!(restored.name.is_none() && restored.names.is_empty());
    assert_eq!(restored.active, id("t1"));
    assert!(!restored.zoom.is_open());
}

/// A workspace opening new tabs while another host reconnects. The two
/// stand-in cores hold every attach open so only the scripted pane can draw.
#[cfg(unix)]
#[gpui::test]
fn a_frame_releases_one_host_slot_and_selection_skips_the_queue(cx: &mut gpui::TestAppContext) {
    use super::{
        commands::window_with_split,
        history::frame,
        worker::{Scripted, size, until},
    };
    use crate::{
        browser::{Scope, Store},
        core_terminals::{CoreTerminalView, worker},
        endpoint::Endpoint,
    };
    use gpui::AppContext as _;
    use sheprd_backend::{Role, SurfaceUpdate};
    use sheprd_client::ConnectTarget;

    let (view, cx, first) = window_with_split(cx, &["t1"]);
    let local_dir = tempfile::tempdir().unwrap();
    let remote_dir = tempfile::tempdir().unwrap();
    let remote = Host::Remote(Scope::endpoint("ssh:box"));
    let backend = Scripted::default();
    let first_view = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.endpoints.push(Endpoint::new(
                "ssh:box".into(),
                "Box".into(),
                ConnectTarget::Ssh {
                    target: "box".into(),
                    session: "work".into(),
                },
                true,
            ));
            view.connect_idle_core_for_test(&Host::Local, local_dir.path());
            view.connect_idle_core_for_test(&remote, remote_dir.path());
            let first_view = view.core_terminals.views[&(first, id("t1"))].clone();
            let link =
                worker::spawn(backend.clone(), id("t1"), size(80, 24), Role::Active).unwrap();
            first_view.update(cx, |pane, cx| pane.relink(link, cx));

            let (scope, workspace) = view.browser_key().unwrap();
            for n in 2..=7 {
                let location = Location::core_terminal(Panes::single(id(&format!("t{n}"))), false);
                Store::update(cx, |store| {
                    store.open(scope.clone(), &workspace, Some(location), None)
                })
                .unwrap();
            }
            for n in 1..=5 {
                let terminal = id(&format!("t{n}"));
                let location = Location::core_terminal(Panes::single(terminal.clone()), false);
                let tab = Store::update(cx, |store| {
                    store.open(
                        Scope::endpoint("ssh:box"),
                        "remote",
                        Some(location.clone()),
                        None,
                    )
                })
                .unwrap();
                view.core_terminals
                    .tabs
                    .insert(tab, TabPanes::restore(remote.clone(), &location).unwrap());
                let link = worker::spawn(
                    Scripted::default(),
                    terminal.clone(),
                    size(80, 24),
                    Role::Active,
                )
                .unwrap();
                let pane = cx.new(|cx| {
                    CoreTerminalView::new(
                        terminal.clone(),
                        link,
                        view.core_look(),
                        view.painter.clone(),
                        false,
                        cx,
                    )
                });
                pane.update(cx, |pane, cx| pane.set_stale(cx));
                view.core_terminals.views.insert((tab, terminal), pane);
            }
            first_view
        })
    });

    let counts = |view: &crate::SheprdWindow, cx: &gpui::App| {
        let terminals = &view.core_terminals;
        [Host::Local, remote.clone()].map(|host| {
            terminals
                .views
                .iter()
                .filter(|((tab, _), pane)| {
                    terminals.host_of(*tab) == host && pane.read(cx).restoring()
                })
                .count()
        })
    };
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.sync_core_views(cx);
            assert_eq!(counts(view, cx), [4, 4]);
            view.sync_core_views(cx);
            assert_eq!(counts(view, cx), [4, 4], "no progress before a frame");
        })
    });

    backend.push(vec![SurfaceUpdate::Frame(frame(80, 24))]);
    until(|| {
        cx.update(|window, cx| {
            first_view.update(cx, |pane, cx| {
                pane.poll(window, cx);
                (!pane.restoring()).then_some(())
            })
        })
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert_eq!(counts(view, cx), [3, 4]);
            view.sync_core_views(cx);
            assert_eq!(counts(view, cx), [4, 4]);
            let terminals = &view.core_terminals;
            let key = terminals
                .restore_waiting
                .iter()
                .find(|(tab, _)| terminals.host_of(*tab) == Host::Local)
                .unwrap()
                .clone();
            assert!(!terminals.views.contains_key(&key));
            view.show_core_pane(key.0, &key.1, window, cx);
            view.sync_core_views(cx);
            assert!(view.core_terminals.views[&key].read(cx).restoring());
            assert_eq!(counts(view, cx), [5, 4]);
        })
    });
}
