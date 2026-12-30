//! A phone near this computer asks Sheprd to show the chat its person reads.

use super::*;
use crate::{
    control::{Request, Response, layout},
    hub::{ChatRow, Workspace},
};
use sheprd_chat_protocol::EndpointId;
use sheprd_client::protocol::AgentStatus;

/// A computer with one Herdr 1 chat, `w1-p3`.
fn with_chat(dir: &std::path::Path) -> Shared {
    let layout = Layout {
        connected: true,
        boot: "b".into(),
        working: 0,
        waiting: 0,
        in_wsl: (0, 0),
        workspaces: vec![Workspace {
            id: "w1".into(),
            label: "app".into(),
            branch: None,
            cwd: "/code/app".into(),
            worktree: None,
            session: None,
            chats: vec![ChatRow {
                pane: "w1-p3".into(),
                tab: "w1-t1".into(),
                endpoint: EndpointId::random(),
                agent: Some("claude".into()),
                title: "Fix presence".into(),
                named: true,
                status: AgentStatus::Unknown,
            }],
            terminals: Vec::new(),
        }],
        ..Layout::default()
    };
    state_with(dir, Hub::offline(layout))
}

fn control(state: &Shared, request: Request) -> Response {
    let (stop, _) = tokio::sync::watch::channel(false);
    crate::server::answer_for_tests(state, &stop, request)
}

/// Stands in for an open Sheprd: takes one layout ask and answers it.
fn desktop(state: &Shared, respond: impl FnOnce(&layout::Ask) -> layout::Answer + Send + 'static) {
    let state = state.clone();
    std::thread::spawn(move || {
        let Response::ChangeAsks { layout, .. } = control(&state, Request::ChangeAsks) else {
            panic!("the daemon did not hand over the ask");
        };
        let ask = layout.first().expect("an ask");
        let (id, answer) = (ask.id, respond(ask));
        assert_eq!(
            control(&state, Request::LayoutAnswer { id, answer }),
            Response::Done
        );
    });
}

fn show(pane: &str, token: &str, automatic: bool) -> HttpRequest<Body> {
    let path = format!("/api/v2/chat/{pane}/show");
    terminal::authorized(post(&path, json!({ "automatic": automatic })), token)
}

#[tokio::test]
async fn sheprd_shows_a_herdr_pane_by_its_id_in_its_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let state = with_chat(dir.path());
    let (_, token) = signed_in(&state, 7);
    control(&state, Request::Status);
    desktop(&state, |ask| {
        assert_eq!((ask.tab, ask.terminal.as_str()), (0, ""));
        let layout::Op::ShowHerdrPane { pane, target } = &ask.op else {
            panic!("not a Herdr pane: {:?}", ask.op);
        };
        assert_eq!(pane, "w1-p3");
        assert!(
            matches!(target, layout::HerdrCloseTarget::Local { scope } if scope.starts_with("local:"))
        );
        layout::Answer::Done
    });
    let (status, _, body) = send(&state, show("w1-p3", &token, false)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_pane_no_window_shows_reaches_the_phone_as_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let state = with_chat(dir.path());
    let (_, token) = signed_in(&state, 7);
    control(&state, Request::Status);
    desktop(&state, |_| layout::Answer::Failed(layout::Failure::Gone));
    let (status, _, body) = send(&state, show("w1-p3", &token, false)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn an_automatic_show_waits_for_the_person_to_be_at_this_computer() {
    let dir = tempfile::tempdir().unwrap();
    let state = with_chat(dir.path());
    let (device, token) = signed_in(&state, 7);
    control(&state, Request::Status);
    let (status, _, body) = send(&state, show("w1-p3", &token, true)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.contains("not at this computer"), "{body}");
    // Near, as the desk's input and the phone's signal mark it.
    state.near().set(&device, true, now_ms());
    desktop(&state, |_| layout::Answer::Done);
    let (status, _, body) = send(&state, show("w1-p3", &token, true)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn an_unknown_chat_or_a_closed_sheprd_is_said_so() {
    let dir = tempfile::tempdir().unwrap();
    let state = with_chat(dir.path());
    assert_eq!(
        send(&state, post("/api/v2/chat/w1-p3/show", json!({})))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (_, token) = signed_in(&state, 7);
    assert_eq!(
        send(&state, show("w9-p1", &token, false)).await.0,
        StatusCode::NOT_FOUND
    );
    // No Sheprd has polled: none is open to show it.
    let (status, _, body) = send(&state, show("w1-p3", &token, false)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("Sheprd is not open"), "{body}");
}
