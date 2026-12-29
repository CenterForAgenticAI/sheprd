//! A space closed or deleted here is told to the chats on its host.

use super::*;
use crate::{
    browser::Location,
    core_terminals::panes::Panes,
    sidebar::layout_tests::{SidebarFixture, fixture_window},
};
use gpui::{TestAppContext, prelude::*};
use sheprd_backend::TerminalId;
use sheprd_chat_protocol::Rejection;
use sheprd_client::ConnectTarget;
use std::path::Path;

/// The next folder the program hears was left, with its command's id.
fn next(stream: &mut Peer) -> (sheprd_chat_protocol::CommandId, PathBuf) {
    loop {
        if let ClientMessage::Command {
            id,
            command: Command::SpaceLeft { folder },
        } = read(stream).expect("still connected")
        {
            return (id, folder);
        }
    }
}

#[test]
fn only_chats_on_that_host_hear_and_an_older_ones_refusal_is_not_shown() {
    let mut harness = Harness::new();
    let mut stream = harness.attach(cursor(1, 0), Vec::new());
    let elsewhere = Route::Ssh("elsewhere".into());
    harness.chats.space_left(&elsewhere, "/src/same");
    harness.chats.space_left(&Route::Local, "");
    harness.chats.space_left(&Route::Local, "/src/api");
    let (id, folder) = next(&mut stream);
    assert_eq!(folder, Path::new("/src/api"));
    send(
        &mut stream,
        &ServerMessage::Ack {
            id,
            rejected: Some(Rejection::Unsupported),
        },
    );
    send(
        &mut stream,
        &change(
            Change::Push {
                entry: agent(1, "on"),
            },
            cursor(1, 1),
        ),
    );
    harness.poll_until(|chats| text(chats) == ["on"]);
    let pane = harness.chats.pane("p1").unwrap();
    assert_eq!(pane.session.rejection(), None);
}

#[test]
fn a_daemon_behind_a_socket_path_may_be_on_another_computer() {
    let socket = ConnectTarget::Socket("/tmp/forwarded.sock".into());
    assert_eq!(Chats::daemon_route(&socket), None);
    assert_eq!(
        Chats::daemon_route(&ConnectTarget::Local),
        Some(Route::Local)
    );
}

#[gpui::test]
fn closing_a_kept_space_tells_the_chats(cx: &mut TestAppContext) {
    closing_a_kept_space_beside(ConnectTarget::Local, cx);
}

#[gpui::test]
fn closing_a_kept_space_beside_a_daemon_on_a_socket_tells_the_chats(cx: &mut TestAppContext) {
    closing_a_kept_space_beside(ConnectTarget::Socket("/tmp/herdr.sock".into()), cx);
}

fn closing_a_kept_space_beside(daemon: ConnectTarget, cx: &mut TestAppContext) {
    let mut harness = Harness::new();
    let mut stream = harness.attach(cursor(1, 0), Vec::new());
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| fixture_window(window, cx));
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.endpoints[0].connection.target = daemon;
            view.live.snapshot = None;
            view.live.missing_installation = true;
            view.refresh_core_session(cx);
            view.chats = harness.chats;
            let tab = Location::core_terminal(Panes::single(TerminalId::new("t1").unwrap()), false);
            let id = view
                .open_kept_workspace(None, Path::new("/src/api"), tab, window, cx)
                .unwrap();
            view.close_kept_workspace(&id, window, cx);
        });
    });
    assert_eq!(next(&mut stream).1, Path::new("/src/api"));
}

#[gpui::test]
fn a_herdr_1_space_that_closed_is_told_to_the_chats(cx: &mut TestAppContext) {
    let mut harness = Harness::new();
    let mut stream = harness.attach(cursor(1, 0), Vec::new());
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.endpoints[0].connection.target = ConnectTarget::Local;
        let mut snapshot: sheprd_client::protocol::ClientShellSnapshot = serde_json::from_str(
            include_str!("../../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"),
        )
        .unwrap();
        snapshot.workspaces[0].new_workspace_cwd = "/src/api".into();
        view.live.snapshot = Some(Arc::new(snapshot));
        view.chats = harness.chats;
        view
    });
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.forget_closed_workspaces(cx);
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.workspaces.clear();
            snapshot.tabs.clear();
            snapshot.panes.clear();
            view.live.snapshot = Some(Arc::new(snapshot));
            view.forget_closed_workspaces(cx);
        });
    });
    assert_eq!(next(&mut stream).1, Path::new("/src/api"));
}
