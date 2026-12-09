//! A chat in a checkout made for a pull request lists it as soon as it
//! attaches, so the rail shows the pull request before the first prompt.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{
    SheprdWindow,
    repo_items::{Kind, SavedContext},
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{Change, Command, PullRequest, SessionInfo};
use sheprd_client::ConnectTarget;

const URL: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1446";
const CHECKOUT: &str = "/work/herdr-gpui-pr-1446";

/// Seeds the note a New worktree from a pull request (or issue) leaves for
/// `CHECKOUT`, and makes the chat pane's workspace `workspace_cwd`.
fn seed(view: &Entity<SheprdWindow>, kind: Kind, workspace_cwd: &str, cx: &mut VisualTestContext) {
    view.update(cx, |view, _| {
        let endpoint = view.endpoints[0].id.clone();
        let saved = SavedContext {
            kind,
            forge: "github".into(),
            repository: "sheprd-labs/herdr-gpui".into(),
            number: 1446,
            title: "Show the pull request at once".into(),
            url: URL.into(),
        };
        view.worktree_origins
            .insert(endpoint, CHECKOUT.into(), Some(saved));
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let workspace = snapshot.panes[0].workspace_id.clone();
        for each in &mut snapshot.workspaces {
            if each.workspace_id == workspace {
                each.new_workspace_cwd = workspace_cwd.into();
            }
        }
    });
}

fn next(stream: &mut Peer) -> (sheprd_chat_protocol::CommandId, Command) {
    match read(stream) {
        Some(ClientMessage::Command { id, command }) => (id, command),
        other => panic!("expected a command, got {other:?}"),
    }
}

/// Queued behind every earlier command, so one sent by mistake shows here
/// rather than after a timeout.
fn marker(view: &Entity<SheprdWindow>, stream: &mut Peer, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| view.chat_send("w1:p1", Command::Cancel, cx));
    assert_eq!(next(stream).1, Command::Cancel);
}

fn listed(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |view, _| {
        view.chats
            .pane("w1:p1")
            .unwrap()
            .session
            .transcript()
            .pull_requests
            .len()
    })
}

#[gpui::test]
fn a_chat_in_a_pull_request_checkout_lists_it_on_attach(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    seed(&view, Kind::PullRequest, CHECKOUT, cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    let (id, command) = next(&mut stream);
    assert_eq!(command, Command::AddPullRequest { url: URL.into() });
    send(&mut stream, &ServerMessage::Ack { id, rejected: None });
    let pull_request = PullRequest::parse(URL).unwrap();
    send(
        &mut stream,
        &change(Change::PullRequest { pull_request }, cursor(1, 1)),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        listed(&view, cx) == 1
    });
    assert!(
        cx.debug_bounds("chat-pull-requests").is_some(),
        "the rail shows the pull request before any prompt"
    );
    for _ in 0..3 {
        poll(&view, &program, cx);
    }
    marker(&view, &mut stream, cx);
}

#[gpui::test]
fn the_sessions_folder_finds_the_checkout_too(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    seed(&view, Kind::PullRequest, "/elsewhere", cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    marker(&view, &mut stream, cx);
    let session = SessionInfo {
        can_steer: false,
        continued: None,
        cwd: Some(CHECKOUT.into()),
        id: "session".into(),
        title: None,
    };
    send(
        &mut stream,
        &change(
            Change::Session {
                session: Some(session),
            },
            cursor(1, 1),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 1))
        })
    });
    poll(&view, &program, cx);
    assert_eq!(
        next(&mut stream).1,
        Command::AddPullRequest { url: URL.into() }
    );
}

#[gpui::test]
fn an_issue_checkout_lists_nothing(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    seed(&view, Kind::Issue, CHECKOUT, cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    for _ in 0..3 {
        poll(&view, &program, cx);
    }
    marker(&view, &mut stream, cx);
    assert_eq!(listed(&view, cx), 0);
}
