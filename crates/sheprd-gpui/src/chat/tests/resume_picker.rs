//! `/resume` in the composer: the picker lists this computer's earlier
//! sessions of the chat's project, and a session a chat already runs is
//! shown rather than started again.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{
    SheprdWindow,
    traces::service::{Snapshot, Status as Traces},
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::SessionInfo;
use sheprd_client::{ConnectTarget, herdr::AgentKind};
use sheprd_traces::{Session, Visibility};

const HOST: &str = "this-mac";

fn session(native_id: &str, cwd: &str, title: &str) -> Session {
    Session {
        id: format!("{HOST}:{native_id}"),
        host_id: HOST.into(),
        host: "mac".into(),
        agent: AgentKind::Claude,
        native_id: native_id.into(),
        user: "me@mac".into(),
        title: Some(title.into()),
        model: None,
        cwd: Some(cwd.into()),
        branch: Some("main".into()),
        agent_version: None,
        started_at: None,
        updated_at: None,
        messages: 3,
        user_messages: 1,
        tool_calls: 0,
        errors: 0,
        tokens_in: 0,
        tokens_out: 0,
        visibility: Visibility::Private,
    }
}

/// A chat running session `current` in `folder`.
fn in_folder(folder: &str) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Ready.")];
    transcript.session = Some(SessionInfo {
        can_steer: false,
        continued: None,
        cwd: Some(folder.into()),
        id: "current".into(),
        title: None,
    });
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

/// The program found, and the traces index holding this chat's session,
/// an earlier one under its folder, and one of another project.
fn index(view: &Entity<SheprdWindow>, folder: &str, cx: &mut VisualTestContext) {
    // The window's own search for the program ends first, so it cannot
    // replace the one held here.
    cx.run_until_parked();
    let sessions = vec![
        session("current", folder, "This chat"),
        session("earlier", &format!("{folder}/crates"), "An earlier fix"),
        session("elsewhere", "/somewhere/else", "Another project"),
    ];
    view.update(cx, |view, _| {
        view.chats.program = crate::chat::Program::Found(PathBuf::from("/opt/herdr-acp"));
        view.traces.status = Traces::Ready(Arc::new(Snapshot {
            sessions,
            local_host: Some(HOST.into()),
            ..Default::default()
        }));
    });
}

fn composer_text(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| {
        let pane = view.chats.pane("w1:p1").unwrap();
        pane.composer.as_ref().unwrap().read(cx).text().to_owned()
    })
}

fn settle(view: &Entity<SheprdWindow>, program: &Program, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    poll(view, program, cx);
}

#[gpui::test]
fn resume_lists_this_projects_sessions_and_shows_the_open_one(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_str().unwrap().to_owned();
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, in_folder(&folder), cx);
    index(&view, &folder, cx);
    cx.simulate_input("/res");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-completion").is_some());
    cx.simulate_input("ume");
    cx.simulate_keystrokes("enter");
    settle(&view, &program, cx);
    // The command opened the picker rather than reaching the agent.
    assert!(cx.debug_bounds("chat-resume-popover").is_some());
    assert_eq!(composer_text(&view, cx), "");
    assert!(cx.debug_bounds("chat-resume-row-0").is_some());
    assert!(cx.debug_bounds("chat-resume-row-1").is_some());
    assert!(cx.debug_bounds("chat-resume-row-2").is_none());
    // The search narrows the list.
    cx.simulate_input("earlier");
    settle(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-row-0").is_some());
    assert!(cx.debug_bounds("chat-resume-row-1").is_none());
    cx.simulate_keystrokes("escape");
    settle(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-popover").is_none());
    // Picking the session this chat runs closes the picker, starting none.
    cx.simulate_input("/resume");
    cx.simulate_keystrokes("enter");
    settle(&view, &program, cx);
    let row = cx.debug_bounds("chat-resume-row-0").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    settle(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-popover").is_none());
    view.read_with(cx, |view, _| {
        assert!(!view.chat_starting());
        assert_eq!(view.chat_running("current").as_deref(), Some("w1:p1"));
        assert!(view.chat_running("earlier").is_none());
    });
}
