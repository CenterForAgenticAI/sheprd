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

/// A space the program hears was left.
struct Left {
    id: sheprd_chat_protocol::CommandId,
    folder: PathBuf,
    open: Vec<PathBuf>,
    space: Option<String>,
}

fn next(stream: &mut Peer) -> Left {
    loop {
        if let ClientMessage::Command {
            id,
            command:
                Command::SpaceLeft {
                    folder,
                    open,
                    space,
                },
        } = read(stream).expect("still connected")
        {
            return Left {
                id,
                folder,
                open,
                space,
            };
        }
    }
}

#[test]
fn only_chats_on_that_host_hear_and_an_older_ones_refusal_is_not_shown() {
    let mut harness = Harness::new();
    let mut stream = harness.attach(cursor(1, 0), Vec::new());
    let elsewhere = Route::Ssh("elsewhere".into());
    harness.chats.space_left(&elsewhere, "/src/same", None, &[]);
    harness.chats.space_left(&Route::Local, "", None, &[]);
    harness
        .chats
        .space_left(&Route::Local, "/src/api", None, &[]);
    let Left { id, folder, .. } = next(&mut stream);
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
    let mut closed = String::new();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.endpoints[0].connection.target = daemon;
            view.live.snapshot = None;
            view.live.missing_installation = true;
            view.refresh_core_session(cx);
            view.chats = harness.chats;
            let tab = Location::core_terminal(Panes::single(TerminalId::new("t1").unwrap()), false);
            let other =
                Location::core_terminal(Panes::single(TerminalId::new("t2").unwrap()), false);
            view.open_kept_workspace(None, Path::new("/src/web"), other, window, cx)
                .unwrap();
            let id = view
                .open_kept_workspace(None, Path::new("/src/api"), tab, window, cx)
                .unwrap();
            view.close_kept_workspace(&id, window, cx);
            closed = id;
        });
    });
    let left = next(&mut stream);
    assert_eq!(left.folder, Path::new("/src/api"));
    assert_eq!(left.space, Some(closed));
    assert_eq!(left.open, [Path::new("/src/web")]);
}

/// What the chats hear as the Herdr 1 spaces `closing` go, in order; `edit`
/// has the snapshot they are in.
fn herdr_1_left(
    edit: impl FnOnce(&mut sheprd_client::protocol::ClientShellSnapshot),
    closing: usize,
    cx: &mut TestAppContext,
) -> Left {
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
        edit(&mut snapshot);
        view.live.snapshot = Some(Arc::new(snapshot));
        view.chats = harness.chats;
        view
    });
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.forget_closed_workspaces(cx);
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.workspaces.drain(..closing);
            snapshot.tabs.clear();
            snapshot.panes.clear();
            view.live.snapshot = Some(Arc::new(snapshot));
            view.forget_closed_workspaces(cx);
        });
    });
    next(&mut stream)
}

#[gpui::test]
fn a_herdr_1_space_that_closed_is_told_to_the_chats(cx: &mut TestAppContext) {
    let left = herdr_1_left(|_| {}, 1, cx);
    assert_eq!(left.folder, Path::new("/src/api"));
    assert!(left.space.is_some());
}

#[gpui::test]
fn a_shell_that_went_into_another_checkout_is_not_its_space(cx: &mut TestAppContext) {
    let left = herdr_1_left(
        |snapshot| {
            // The first is the main checkout's, its shell in the worktree.
            let worktree = |linked| sheprd_client::protocol::ClientShellWorktree {
                key: "r".into(),
                label: "r".into(),
                is_linked_worktree: linked,
            };
            let mut other = snapshot.workspaces[0].clone();
            other.workspace_id = "w2".into();
            other.worktree = Some(worktree(true));
            snapshot.workspaces[0].worktree = Some(worktree(false));
            snapshot.workspaces.push(other);
        },
        2,
        cx,
    );
    assert_eq!(left.space.as_deref(), Some("w2"));
}
