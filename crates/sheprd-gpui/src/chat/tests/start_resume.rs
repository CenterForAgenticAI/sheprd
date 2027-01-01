//! Continuing an earlier session as a chat: its tab opens in the session's
//! own folder and its line asks `herdr-acp` to `--resume` it, only on this
//! computer, and a session a chat runs is never started again.

use super::*;
use crate::{
    chat::{
        resume::Resume,
        start::{self, AgentChoice, command_line},
    },
    sidebar::layout_tests::fixture_window,
    window::MockPeer,
};
use serde_json::json;
use sheprd_chat_protocol::Agent;
use sheprd_client::protocol::{ClientMessage as DaemonMessage, ClientPaneInputEvent};

const SESSION: &str = "0c6f0c39-3c1e-4b7e-9a51-6d1b8e2d7f10";

fn resume() -> Resume {
    Resume::provider(SESSION.into(), PathBuf::from("/repo/worktrees/feature"))
}

#[gpui::test]
fn a_resumed_chat_opens_in_its_folder_and_types_resume(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            assert!(view.can_resume_chat());
            let edit = Resume::prompt(
                sheprd_chat_protocol::thread::ThreadId::random(),
                sheprd_chat_protocol::EntryId(1),
                "/repo".into(),
            );
            assert!(matches!(
                view.start_resumed_chat(Agent::Claude, None, edit, true, cx),
                Err(start::Error::EditUnsupported)
            ));
            assert!(!view.chat_starting());
            view.start_resumed_chat(Agent::Claude, None, resume(), true, cx)
                .unwrap();
            // Only that one start continues the session.
            assert!(view.chats.resume.is_none());
            // The session is held until its chat shows: a second start for
            // it, from any window, is refused rather than writing it twice.
            assert!(matches!(
                view.start_resumed_chat(Agent::Claude, None, resume(), true, cx),
                Err(start::Error::ResumeStarting)
            ));
        })
    });
    let tab = peer.request();
    assert_eq!(tab["method"], "tab.create");
    assert_eq!(tab["params"]["cwd"], "/repo/worktrees/feature");
    assert_eq!(tab["params"]["focus"], true);
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
            assert!(view.flash.is_none(), "{:?}", view.flash);
        })
    });
    let typed = std::iter::repeat_with(|| peer.receive())
        .take(8)
        .find(|message| matches!(message, DaemonMessage::ClientShellPaneInput { .. }));
    let line = command_line(Agent::Claude, AgentChoice::Fixed, None, Some(&resume()));
    assert!(
        line.contains(&format!("--resume {SESSION} claude")),
        "{line}"
    );
    assert_eq!(
        typed.unwrap(),
        DaemonMessage::ClientShellPaneInput {
            pane_id: "w1:p9".into(),
            events: vec![
                ClientPaneInputEvent::TextCommit(line),
                crate::menu::enter_key(),
            ],
        }
    );
}

#[gpui::test]
fn a_session_is_resumed_only_on_this_computer(cx: &mut gpui::TestAppContext) {
    let peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Ssh {
                target: "host".into(),
                session: "default".into(),
            };
            assert!(view.can_start_chat());
            assert!(!view.can_resume_chat());
            assert!(matches!(
                view.start_resumed_chat(Agent::Claude, None, resume(), true, cx),
                Err(start::Error::ResumeRemote)
            ));
            assert!(!view.chat_starting());
            assert!(view.chats.resume.is_none());
        })
    });
}

#[test]
fn a_fork_passes_only_the_fresh_continuation_id() {
    let id = sheprd_chat_protocol::thread::ThreadId::random();
    let fork = Resume::fork(id, PathBuf::from("/repo"));
    let mut argv = vec!["sheprd-acp".to_owned(), "codex".to_owned()];
    fork.insert_into(&mut argv);
    assert_eq!(
        argv,
        ["sheprd-acp", "--continuation", &id.to_string(), "codex"]
    );
    let line = command_line(Agent::Codex, AgentChoice::Open, None, Some(&fork));
    assert!(line.contains(&format!("--continuation {id} codex")));
    assert!(!line.contains("--resume"));
}

#[gpui::test]
fn a_prompt_fork_is_pending_immediately_and_clears_on_failure(cx: &mut gpui::TestAppContext) {
    use sheprd_chat_protocol::{
        SessionInfo,
        thread::{Thread, ThreadId},
    };
    let (view, _peer, cx) = overlay::open(cx, sheprd_client::ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.thread = Some(Thread::new(ThreadId::random(), Agent::Claude));
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: None,
        id: "source".into(),
        title: None,
    });
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                text: "First".into(),
                files: 0,
                guest: None,
                note: None,
            },
        },
        agent(2, "Reply"),
    ];
    let _stream = overlay::attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    cx.run_until_parked();
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-fork-1").is_some());
    assert!(cx.debug_bounds("chat-fork-2").is_none());
    let empty = tempfile::tempdir().unwrap();
    view.update(cx, |view, cx| {
        view.chats.program = crate::chat::Program::Found(empty.path().join("missing"));
        view.fork_prompt_or_flash("w1:p1".into(), EntryId(1), cx);
        assert!(view.chats.forking);
        assert!(view.flash.is_some());
        assert!(matches!(
            view.fork_prompt("w1:p1".into(), EntryId(1), true, || true, cx),
            Err(fork::Error::Busy)
        ));
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.chats.forking);
        assert!(view.flash.is_some());
        assert!(!view.chat_starting());
    });
}
