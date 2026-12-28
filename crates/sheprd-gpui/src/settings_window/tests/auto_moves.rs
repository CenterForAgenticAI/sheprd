//! Settings > General > Automatic moves: the switch, and one per host.
use super::*;
use crate::config::{TeleportConfig, preferences::Preference};
use crate::endpoint::Endpoint;
use crate::settings_window::controls::preferences::PreferenceIo;
use gpui::{px, size};
use sheprd_client::ConnectTarget;
use std::sync::{Arc, Mutex};

fn click(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let at = cx.debug_bounds(id).unwrap().center();
    cx.simulate_click(at, Default::default());
    cx.run_until_parked();
}

#[gpui::test]
fn the_person_allows_moves_and_each_host(cx: &mut TestAppContext) {
    for id in ["general-auto-moves", "general-auto-move-hosts"] {
        let hits = catalog::search("automatic moves");
        let title = catalog::search("worktrees may move");
        assert!(
            hits.iter()
                .chain(&title)
                .any(|&index| catalog::CATALOG[index].id == id),
            "{id}"
        );
    }
    // The page lists the main window's hosts, so that window stays open.
    let main = cx.add_window(crate::sidebar::layout_tests::fixture_window);
    let weak = main
        .update(cx, |main, _, cx| {
            main.endpoints[0].connection.target = ConnectTarget::Local;
            main.endpoints.push(Endpoint::new(
                "ssh:dev".into(),
                "Dev Box".into(),
                ConnectTarget::Ssh {
                    target: "dev-box".into(),
                    session: "default".into(),
                },
                true,
            ));
            cx.weak_entity()
        })
        .unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = SettingsWindow::new(weak, cx);
        view.section = Section::General;
        view
    });
    cx.simulate_resize(size(px(960.), px(2600.)));
    let edits = Arc::new(Mutex::new(Vec::new()));
    let answer = |id: &str, allowed, known: &TeleportConfig| Preference::TeleportAutoMoveHost {
        id: id.into(),
        allowed,
        known: known.clone(),
    };
    let known =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.config.teleport.clone());
    let captured = edits.clone();
    view.update(cx, |view, cx| {
        view.controls.preference_io = Some(PreferenceIo::recording(move |edit| {
            captured.lock().unwrap().push(edit);
        }));
        assert!(!view.is_modified("general-auto-moves"));
        assert!(!view.is_modified("general-auto-move-hosts"));
        // A host allowed before that is no longer saved can be taken out.
        view.config.teleport.auto_move_allowed_hosts = vec!["ssh:gone".into()];
        assert!(view.is_modified("general-auto-move-hosts"));
        cx.notify();
    });
    let before = known(cx);
    click(cx, "general-auto-move-host-ssh:gone-toggle");
    assert_eq!(
        edits.lock().unwrap().pop(),
        Some(answer("ssh:gone", false, &before))
    );
    click(cx, "general-auto-moves-toggle");
    assert_eq!(
        edits.lock().unwrap().pop(),
        Some(Preference::TeleportAutoMoves(false))
    );
    view.update(cx, |view, cx| {
        view.config.teleport.auto_move_allowed_hosts.clear();
        cx.notify();
    });
    let before = known(cx);
    click(cx, "general-auto-move-host-ssh:dev-toggle");
    assert_eq!(
        edits.lock().unwrap().pop(),
        Some(answer("ssh:dev", true, &before))
    );
    // Windows runs no Teleport on its own computer, so offers no row for it.
    #[cfg(unix)]
    {
        let before = known(cx);
        click(cx, "general-auto-move-host-local-toggle");
        assert_eq!(
            edits.lock().unwrap().pop(),
            Some(answer("local", true, &before))
        );
    }
}
