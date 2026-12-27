use super::*;
use crate::{
    browser::{Location, Store},
    control::protocol::work::{Reply, SpaceNaming, SpaceRenameInfo},
    core_terminals::panes::Panes,
    window::MockPeer,
};
use sheprd_backend::TerminalId;

fn renamed(response: Response) -> SpaceRenameInfo {
    match response {
        Response::Work {
            reply: Reply::SpaceRenamed { space },
        } => space,
        response => panic!("space rename answer: {response:?}"),
    }
}

#[gpui::test]
fn a_kept_space_is_marked_once_and_unmarked(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            let folder = if cfg!(windows) {
                "C:/src/own"
            } else {
                "/src/own"
            };
            let terminal = TerminalId::new("t1").unwrap();
            let location = Location::core_terminal(Panes::single(terminal.clone()), false);
            let id = view
                .open_kept_workspace(
                    Some("fix login"),
                    std::path::Path::new(folder),
                    location,
                    window,
                    cx,
                )
                .unwrap();
            let tab = view.core_terminals.tab_of(&terminal).unwrap();
            let scope = crate::browser::scope(&view.endpoints[0]);
            view.core_terminals.place_for_test(tab, scope.clone(), &id);
            let caller = Caller {
                terminal_id: Some("t1".into()),
                ..caller(None)
            };
            let label = |cx: &App| {
                let store = cx.global::<Store>();
                store.kept_workspace(&scope, &id).unwrap().label.clone()
            };

            let on = SpaceNaming::Prefix("auto: ".into());
            for _ in 0..2 {
                let info = renamed(rename::rename(view, &caller, &on, cx));
                assert_eq!((info.workspace, info.label), (id.clone(), label(cx)));
                assert_eq!(label(cx), "auto: fix login");
            }

            let off = SpaceNaming::RemovePrefix("auto: ".into());
            let info = renamed(rename::rename(view, &caller, &off, cx));
            assert_eq!(info.previous, "auto: fix login");
            assert_eq!(label(cx), "fix login");

            // Taking off all there is would leave the space without a name.
            let all = SpaceNaming::RemovePrefix("fix login".into());
            let refused = rename::rename(view, &caller, &all, cx);
            assert_eq!(error_code(&refused), Some(ErrorCode::InvalidRequest));
            assert_eq!(label(cx), "fix login");

            // A mark that would cut the name is refused, not half applied.
            let long = "x".repeat(200);
            let to = SpaceNaming::Label(long.clone());
            assert_eq!(renamed(rename::rename(view, &caller, &to, cx)).label, long);
            let refused = rename::rename(view, &caller, &on, cx);
            assert_eq!(error_code(&refused), Some(ErrorCode::InvalidRequest));
            assert_eq!(label(cx), long);
        })
    });
}

#[gpui::test]
fn a_herdr_1_space_is_renamed_by_its_daemon(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["workspace.rename"]);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        peer.prepare(&mut view, cx);
        view
    });
    let info = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let on = SpaceNaming::Prefix("auto: ".into());
            renamed(rename::rename(view, &caller(Some("w1")), &on, cx))
        })
    });
    let request = peer.request();
    assert_eq!(request["method"], "workspace.rename");
    assert_eq!(request["params"]["workspace_id"], "w1");
    assert_eq!(request["params"]["label"], info.label);
    assert_eq!(info.label, format!("auto: {}", info.previous));
}

/// Herdr 1 answers with a snapshot later, so a script's next command must
/// build on the name just asked for, not the one still shown.
#[gpui::test]
fn a_herdr_1_mark_comes_off_before_the_snapshot_shows_it(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["workspace.rename"]);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        peer.prepare(&mut view, cx);
        view
    });
    let rename = |naming: SpaceNaming, cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                renamed(rename::rename(view, &caller(Some("w1")), &naming, cx))
            })
        })
    };
    let marked = rename(SpaceNaming::Prefix("auto: ".into()), cx);
    let original = marked.previous;
    let first = peer.request();
    assert_eq!(first["params"]["label"], marked.label);
    let off = rename(SpaceNaming::RemovePrefix("auto: ".into()), cx);
    assert_eq!((off.previous, &off.label), (marked.label, &original));
    // The next request goes out once the daemon answered the first.
    let id = first["id"].as_str().unwrap();
    peer.respond(
        "boot-v1",
        id,
        &serde_json::json!({"id": id, "result": {"type": "ok"}}),
    );
    assert_eq!(peer.request()["params"]["label"], original);

    // The person renames it from the menu: the shown name is marked again.
    rename(SpaceNaming::Label("new".into()), cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let endpoint = view.endpoints[0].id.clone();
            view.note_manual_herdr_rename(&endpoint, "boot-v1", "w1", cx);
        })
    });
    let marked = rename(SpaceNaming::Prefix("auto: ".into()), cx);
    assert_eq!(marked.label, format!("auto: {original}"));

    // A name somebody else gave meanwhile is the one marked next.
    view.update(cx, |view, _| {
        let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let workspace = snapshot
            .workspaces
            .iter_mut()
            .find(|workspace| workspace.workspace_id == "w1");
        workspace.unwrap().label = "by hand".into();
    });
    let marked = rename(SpaceNaming::Prefix("auto: ".into()), cx);
    assert_eq!(marked.label, "auto: by hand");
}
