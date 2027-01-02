use super::*;
use crate::chat::drafts::Drafts;
use crate::chat::{chats::SendButton, session::Session};
use sheprd_chat_protocol::{
    Agent, Permission, PermissionId, PermissionOption, Rejection, SessionInfo,
    thread::{Thread, ThreadId},
};

fn approval() -> ServerMessage {
    let mut initial = moltis_models("opaque-east");
    if let ServerMessage::Snapshot { transcript, .. } = &mut initial {
        transcript.permissions.push(Permission {
            id: PermissionId(42),
            title: "Allow history transfer to east.example.test?".into(),
            options: vec![PermissionOption {
                id: "allow".into(),
                kind: Default::default(),
                name: "Allow once".into(),
            }],
            call_id: None,
            question: None,
            guest: None,
        });
    }
    initial
}

fn answer() -> Command {
    Command::Answer {
        permission: PermissionId(42),
        option: "allow".into(),
    }
}

#[test]
fn a_moltis_reconnect_never_replays_an_unacknowledged_prompt_or_consent() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    session.receive(approval()).unwrap();
    let mut ids = Vec::new();
    for cmd in [
        answer(),
        Command::Prompt {
            text: "first".into(),
            attachments: vec![],
            origin: None,
        },
        Command::SetOption {
            id: "model".into(),
            value: sheprd_chat_protocol::OptionValue::Choice {
                id: "opaque-west".into(),
            },
        },
    ] {
        let ClientMessage::Command { id, .. } = session.submit(cmd).unwrap() else {
            panic!()
        };
        ids.push(id);
    }
    session.lost(&Error::Closed);
    assert!(session.submit(answer()).is_err());
    session.begin();
    assert!(session.resend().is_empty());
    for id in ids {
        assert_eq!(
            session.take_ack(id),
            Some(Some(Rejection::AgentUnavailable))
        );
    }
    session.receive(welcome()).unwrap();
    assert!(
        session.submit(answer()).is_err(),
        "a greeting alone is insufficient"
    );
    session.receive(approval()).unwrap();
    assert!(!session.answering(PermissionId(42)));
    assert!(matches!(
        session.submit_to(answer(), |_| Err(Error::NotAttached)),
        Err(Error::NotAttached)
    ));
    assert!(!session.answering(PermissionId(42)));
}

#[gpui::test]
fn disconnected_moltis_disables_send_and_preserves_the_draft(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = overlay::attach_with(&view, &program, approval(), cx);
    type_in(&view, "review me", cx);
    view.update(cx, |w, cx| {
        let pane = w.chats.pane_mut("w1:p1").unwrap();
        pane.session.lost(&Error::Closed);
        assert_eq!(pane.send_button("review me"), SendButton::Off);
        assert!(pane.send(answer()).is_err());
        w.send_chat_composer("w1:p1", cx);
        let pane = w.chats.pane_mut("w1:p1").unwrap();
        assert!(pane.session.resend().is_empty());
        assert!(!pane.session.sending_prompt());
    });
    assert_eq!(composer_text(&view, cx), "review me");
}

#[gpui::test]
fn stale_buttons_do_not_answer_a_reused_permission_id(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = overlay::attach_with(&view, &program, approval(), cx);
    view.update(cx, |w, _| {
        let pane = w.chats.pane_mut("w1:p1").unwrap();
        let review = models::Review::shown(pane, &pane.session.transcript().permissions[0]);
        assert!(review.current(pane));
        let mut changed = approval();
        if let ServerMessage::Snapshot { transcript, .. } = &mut changed {
            transcript.permissions[0].title = "Approve a different account?".into();
        }
        pane.session.receive(changed).unwrap();
        assert!(!review.current(pane));
        let mut replacement = approval();
        if let ServerMessage::Snapshot { cursor: epoch, .. } = &mut replacement {
            *epoch = cursor(2, 0);
        }
        pane.session.receive(replacement).unwrap();
        assert!(!review.current(pane));
    });
}

#[gpui::test]
fn reconstructed_composer_restores_only_the_exact_thread_without_answering(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("drafts.json");
    let id = ThreadId::random();
    let session = uuid::Uuid::new_v4().to_string();
    let snapshot = |thread| {
        let mut state = approval();
        if let ServerMessage::Snapshot { transcript, .. } = &mut state {
            transcript.thread = Some(Thread::new(thread, Agent::Moltis));
            transcript.session = Some(SessionInfo {
                restored_entries: Default::default(),
                can_steer: false,
                continued: None,
                cwd: None,
                id: session.clone(),
                title: None,
            });
        }
        state
    };
    cx.update(|cx| Drafts::reopen(file.clone(), cx));
    {
        let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
        let program = Program::new();
        let _stream = overlay::attach_with(&view, &program, snapshot(id), cx);
        type_in(&view, "unsent review", cx);
        cx.run_until_parked();
    }
    // Same pane and socket, different thread. Even the same model, session
    // and permission number do not grant the new chat this draft.
    cx.update(|cx| Drafts::reopen(file.clone(), cx));
    {
        let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
        let program = Program::new();
        let _stream = overlay::attach_with(&view, &program, snapshot(ThreadId::random()), cx);
        assert!(composer_text(&view, cx).is_empty());
        type_in(&view, "other draft", cx);
        cx.run_until_parked();
    }
    cx.update(|cx| Drafts::reopen(file.clone(), cx));
    let disk = std::fs::read_to_string(&file).unwrap();
    assert!(disk.contains("unsent review") && disk.contains("other draft"));
    assert!(!disk.contains("east.example.test") && !disk.contains("Allow once"));
    {
        let (view, _peer, cx) = overlay::open(
            cx,
            ConnectTarget::Ssh {
                target: "unused.invalid".into(),
                session: "test".into(),
            },
        );
        let program = Program::new();
        let _stream = overlay::attach_with(&view, &program, snapshot(id), cx);
        assert!(composer_text(&view, cx).is_empty());
    }
    cx.update(|cx| Drafts::reopen(file, cx));
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = overlay::attach_with(&view, &program, snapshot(id), cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    overlay::poll(&view, &program, cx);
    assert_eq!(composer_text(&view, cx), "unsent review");
    view.read_with(cx, |w, _| {
        let pane = w.chats.pane("w1:p1").unwrap();
        assert!(!pane.session.answering(PermissionId(42)));
        assert!(!pane.session.sending_prompt());
        assert!(pane.session.transcript().queued.is_empty());
    });
}

#[gpui::test]
fn reopening_drafts_during_login_never_retains_the_key(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("drafts.json");
    cx.update(|cx| Drafts::reopen(file.clone(), cx));
    {
        let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
        let program = Program::new();
        let mut stream = overlay::attach_with(
            &view,
            &program,
            needs(AuthState::Required {
                message: "Sign in".into(),
            }),
            cx,
        );
        type_in(&view, "pending message", cx);
        let auth = auth_of(needs(AuthState::InProgress {
            method_id: "api_key".into(),
            url: None,
            user_code: None,
            instructions: "Enter key".into(),
            expects_code: true,
            code_label: None,
        }));
        send(&mut stream, &change(Change::Auth { auth }, cursor(1, 1)));
        wait_until(|| {
            overlay::poll(&view, &program, cx);
            composer_text(&view, cx).is_empty()
        });
        type_in(&view, "fake-secret", cx);
        cx.run_until_parked();
    }
    cx.update(|cx| Drafts::reopen(file.clone(), cx));
    let disk = std::fs::read_to_string(file).unwrap();
    assert!(disk.contains("pending message"));
    assert!(!disk.contains("fake-secret"));
}

/// A chat of `agent` in `thread`, with a session of its own.
fn held_by(agent: Agent, thread: ThreadId, epoch: u128) -> ServerMessage {
    let mut state = moltis_models("opaque-east");
    if let ServerMessage::Snapshot { transcript, cursor } = &mut state {
        *cursor = super::cursor(epoch, 0);
        transcript.agent = agent.display_name().into();
        transcript.thread = Some(Thread::new(thread, agent));
        transcript.session = Some(SessionInfo {
            restored_entries: Default::default(),
            can_steer: false,
            continued: None,
            cwd: None,
            id: uuid::Uuid::new_v4().to_string(),
            title: None,
        });
    }
    state
}

fn show(
    view: &Entity<SheprdWindow>,
    program: &Program,
    state: ServerMessage,
    cx: &mut VisualTestContext,
) {
    view.update(cx, |w, _| {
        let pane = w.chats.pane_mut("w1:p1").unwrap();
        pane.session.receive(state).unwrap();
    });
    overlay::poll(view, program, cx);
}

#[gpui::test]
fn switching_agents_in_a_thread_keeps_what_is_unsent(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let thread = ThreadId::random();
    let _stream = overlay::attach_with(&view, &program, held_by(Agent::Moltis, thread, 1), cx);
    type_in(&view, "half a message", cx);
    let attachments = |cx: &mut VisualTestContext| {
        view.read_with(cx, |w, _| w.chats.pane("w1:p1").unwrap().attachments.len())
    };
    view.update(cx, |w, _| {
        let pane = w.chats.pane_mut("w1:p1").unwrap();
        pane.attachments.push("/tmp/notes.md".into());
    });
    // To another agent, back, and to a new session of the same agent.
    for (epoch, agent) in [
        (2, Agent::Claude),
        (3, Agent::Moltis),
        (4, Agent::Moltis),
        (5, Agent::Claude),
    ] {
        show(&view, &program, held_by(agent, thread, epoch), cx);
        assert_eq!(composer_text(&view, cx), "half a message");
        assert_eq!(attachments(cx), 1);
        let drafts = cx.update(|_, cx| Drafts::list(cx));
        assert_eq!(drafts.len(), 1, "the draft moves, never doubles");
        view.read_with(cx, |w, _| {
            let pane = w.chats.pane("w1:p1").unwrap();
            assert_eq!(drafts[0].chat, pane.draft_chat());
        });
    }
    // Another conversation in the same pane gets none of it.
    show(&view, &program, held_by(Agent::Moltis, thread, 6), cx);
    let other = held_by(Agent::Moltis, ThreadId::random(), 7);
    show(&view, &program, other, cx);
    assert_eq!(composer_text(&view, cx), "");
    assert_eq!(attachments(cx), 0);
}

#[gpui::test]
fn switching_agents_during_a_sign_in_drops_its_key(cx: &mut TestAppContext) {
    for (from, to) in [
        (Agent::Moltis, Agent::Claude),
        (Agent::Claude, Agent::Moltis),
    ] {
        cx.update(|cx| cx.set_global(Drafts::default()));
        let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
        let program = Program::new();
        let thread = ThreadId::random();
        let _stream = overlay::attach_with(&view, &program, held_by(from, thread, 1), cx);
        type_in(&view, "half a message", cx);
        let mut asking = held_by(from, thread, 2);
        if let ServerMessage::Snapshot { transcript, .. } = &mut asking {
            transcript.auth = auth_of(needs(AuthState::InProgress {
                method_id: "api_key".into(),
                url: None,
                user_code: None,
                instructions: "Enter key".into(),
                expects_code: true,
                code_label: None,
            }));
        }
        show(&view, &program, asking, cx);
        assert_eq!(composer_text(&view, cx), "");
        type_in(&view, "fake-secret", cx);
        let stored = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = stored.clone();
        let _watch = cx.update(|_, cx| {
            cx.observe_global::<Drafts>(move |cx| {
                seen.borrow_mut()
                    .extend(Drafts::list(cx).into_iter().map(|draft| draft.text));
            })
        });
        show(&view, &program, held_by(to, thread, 3), cx);
        assert_eq!(composer_text(&view, cx), "half a message");
        let drafts = cx.update(|_, cx| Drafts::list(cx));
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].text, "half a message");
        assert!(!stored.borrow().iter().any(|text| text.contains("secret")));
    }
}
