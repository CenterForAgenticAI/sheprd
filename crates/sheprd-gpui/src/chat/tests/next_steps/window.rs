use crate::chat::tests::{
    next_steps::{TextShortcut, handed_over, idle, ship},
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext, px};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;

fn offered() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Done.\n::next Commit\n::next Run it")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn live_recommendations_refresh_while_the_transcript_is_unchanged(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.workspaces[0].worktree.as_mut().unwrap().key =
            crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Done.")]),
        cx,
    );
    let seed = |pr, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            view.seed_chat_own_pull_request("w1:p1", pr);
            cx.notify();
        });
        poll(&view, &program, cx);
    };
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    seed(crate::pull_request::ci_fixture().unwrap(), cx);
    assert!(cx.debug_bounds("chat-next-0").is_some());
    let dismiss = cx.debug_bounds("chat-next-dismiss").unwrap();
    cx.simulate_click(dismiss.center(), Modifiers::default());
    seed(crate::pull_request::ci_fixture().unwrap(), cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    let mut fresh = crate::pull_request::ci_fixture().unwrap();
    fresh.head_ref_oid = "f".repeat(40);
    seed(fresh, cx);
    assert!(cx.debug_bounds("chat-next-0").is_some());
    seed(crate::pull_request::green_fixture().unwrap(), cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
}

#[gpui::test]
fn ssh_reported_pull_requests_use_host_facts_instead_of_badge_tone(cx: &mut TestAppContext) {
    use crate::pull_request::{MergeState, ReviewDecision, State, Tone, ci_fixture};
    use crate::remote::host_pull_requests::HostPullRequests;
    use sheprd_remote_control::control::{
        pull_requests::{PullRequests, WorkspacePullRequest},
        recommendations::PrFacts,
    };

    let (view, _peer, cx) = open(
        cx,
        ConnectTarget::Ssh {
            target: "me@studio".into(),
            session: "default".into(),
        },
    );
    let (endpoint_id, boot_id, workspace_id, cwd, branch) = view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let ws = &mut snapshot.workspaces[0];
        // SSH origins require a POSIX repository key even when tests run on Windows.
        ws.worktree.as_mut().unwrap().key = "/fixture/agent-launcher/.git".into();
        ws.branch = Some("fix-ci".into());
        (
            view.endpoints[0].id.clone(),
            snapshot.boot_id.clone(),
            ws.workspace_id.clone(),
            ws.new_workspace_cwd.clone(),
            "fix-ci".to_owned(),
        )
    });
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Done.")]),
        cx,
    );
    let apply = |facts: Option<PrFacts>, cx: &mut gpui::VisualTestContext| -> Vec<String> {
        view.update(cx, |view, cx| {
            HostPullRequests::seed(
                cx,
                &endpoint_id,
                PullRequests {
                    boot_id: boot_id.clone(),
                    entries: vec![WorkspacePullRequest {
                        workspace_id: workspace_id.clone(),
                        cwd: cwd.clone(),
                        branch: branch.clone(),
                        number: 42,
                        url: "https://github.com/acme/api/pull/42".into(),
                        tone: Tone::Attention,
                        title: "Fix checks".into(),
                        state: State::Open,
                        details: None,
                        facts,
                        head_oid: "0123456789abcdef0123456789abcdef01234567".into(),
                    }],
                    ..PullRequests::default()
                },
            );
            assert!(view.apply_reported_pull_requests(cx));
            let chat = view.chats.pane("w1:p1").unwrap();
            view.chat_recommendations(chat, cx)
                .hints
                .into_iter()
                .map(|hint| hint.label)
                .collect()
        })
    };

    // Failed CI with no conflicts must suggest "Fix CI", never "Resolve conflicts".
    let ci_pr = ci_fixture().unwrap();
    assert_eq!(ci_pr.tone(), Tone::Attention);
    assert_eq!(apply(PrFacts::of(&ci_pr), cx), vec!["Fix CI"]);

    // Requested changes and behind-base status from the host survive too.
    let mut review_pr = crate::pull_request::green_fixture().unwrap();
    review_pr.review_decision = ReviewDecision::ChangesRequested;
    review_pr.merge_state_status = MergeState::Behind;
    review_pr.base_ref_name = "main".into();
    assert_eq!(
        apply(PrFacts::of(&review_pr), cx),
        vec!["Address review feedback", "Merge main"]
    );

    // An older host without `facts` must not infer conflicts from `Tone::Attention`.
    assert!(apply(None, cx).is_empty());
}

#[gpui::test]
fn reactions_send_agreement_once_and_show_the_agents_badge(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{
        Agent, SessionInfo, TurnEnd, TurnSummary,
        thread::{Thread, ThreadId},
    };

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                text: "What's next?".into(),
                files: 0,
                note: None,
                guest: None,
            },
        },
        agent(2, "::react 👀\nChecking."),
        agent(3, "Should I fix it?"),
        Entry {
            id: EntryId(4),
            kind: EntryKind::Turn(TurnSummary {
                duration_ms: 10,
                ended_ms: None,
                end: TurnEnd::Done,
                model: None,
                patch: None,
                tokens: None,
            }),
        },
    ];
    let mut transcript = idle(entries);
    transcript.thread = Some(Thread::new(ThreadId::random(), Agent::Claude));
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: None,
        id: "source".into(),
        title: None,
    });
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-reaction-1").is_some());
    assert!(cx.debug_bounds("chat-agree-2").is_none());
    assert!(cx.debug_bounds("chat-fork-1").is_some());
    assert!(cx.debug_bounds("chat-agree-1").is_none());
    assert!(cx.debug_bounds("chat-fork-3").is_none());
    let button = cx.debug_bounds("chat-agree-3").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command:
                Command::Prompt {
                    text,
                    origin,
                    attachments,
                },
            ..
        }) => {
            assert_eq!(text, sheprd_chat_protocol::reaction::AGREE);
            assert_eq!(origin, Some(TYPED_HERE));
            assert!(attachments.is_empty());
        }
        other => panic!("expected a prompt, got {other:?}"),
    }
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-agree-3").is_none());
    assert!(cx.debug_bounds("chat-reaction-3").is_some());
}

#[gpui::test]
fn a_chip_with_a_command_runs_it_without_a_prompt(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.runs_commands = true;
    transcript.private_commands = true;
    transcript.entries = vec![agent(1, "Done.\n::next Run the tests `$ just test`")];
    let offered = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let mut stream = attach_with(&view, &program, offered, cx);
    poll(&view, &program, cx);
    let chip = cx.debug_bounds("chat-next-0").unwrap();
    assert!(
        chip.size.height < px(40.),
        "the command is not on the button"
    );
    cx.simulate_click(chip.center(), Modifiers::default());
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::RunCommand { line },
            ..
        }) => assert_eq!(line, "just test"),
        other => panic!("a command, got {other:?}"),
    }
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
}

#[gpui::test]
fn a_chip_sends_its_suggestion_once_and_goes_away(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, offered(), cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-1").is_some());
    let chip = cx.debug_bounds("chat-next-1").unwrap();
    cx.simulate_click(
        chip.center(),
        Modifiers {
            alt: true,
            ..Default::default()
        },
    );
    let draft = |cx: &gpui::VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.chats
                .panes()
                .next()
                .unwrap()
                .composer
                .as_ref()
                .unwrap()
                .read(cx)
                .text()
                .to_owned()
        })
    };
    assert_eq!(draft(cx), "Run it");
    cx.simulate_keystrokes(crate::actions::HISTORY_KEYS[0]);
    assert_eq!(draft(cx), "");
    poll(&view, &program, cx);
    let chip = cx.debug_bounds("chat-next-1").unwrap();
    cx.simulate_click(chip.center(), Modifiers::default());
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::Prompt { text, origin, .. },
            ..
        }) => {
            assert_eq!(text, "Run it");
            assert_eq!(origin, Some(TYPED_HERE));
        }
        other => panic!("a prompt, got {other:?}"),
    }
    // Gone before the prompt reaches the transcript: no second send.
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
}

#[gpui::test]
fn holding_then_clicking_combines_suggestions_until_enter(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, offered(), cx);
    let run = cx.debug_bounds("chat-next-1").unwrap().center();
    cx.simulate_mouse_down(run, gpui::MouseButton::Left, Modifiers::default());
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.simulate_mouse_up(run, gpui::MouseButton::Left, Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-1").is_none());
    assert!(cx.debug_bounds("chat-next-all").is_none());
    let commit = cx.debug_bounds("chat-next-0").unwrap().center();
    cx.simulate_click(commit, Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    cx.simulate_input(" please");
    cx.simulate_keystrokes("enter");
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::Prompt { text, .. },
            ..
        }) => assert_eq!(text, "Run it\nCommit please"),
        other => panic!("expected the combined prompt, got {other:?}"),
    }
}

#[gpui::test]
fn add_all_drafts_three_in_order_with_full_shortcut_text(cx: &mut TestAppContext) {
    cx.update(|cx| crate::text_shortcuts::Store::hold(cx, ship()));
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let reply = agent(1, "::next Test 🦀\n::next Review\n::next shortcut:ship");
    let _stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![reply]), cx);
    let all = cx.debug_bounds("chat-next-all").unwrap().center();
    cx.simulate_click(all, Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    view.read_with(cx, |view, cx| {
        let pane = view.chats.pane("w1:p1").unwrap();
        assert_eq!(
            pane.composer.as_ref().unwrap().read(cx).text(),
            "Test 🦀\nReview\nCommit, push, and open a PR"
        );
    });
}

#[gpui::test]
fn alt_click_then_typing_hides_the_other_choices(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, offered(), cx);
    let chip = cx.debug_bounds("chat-next-0").unwrap().center();
    cx.simulate_click(
        chip,
        Modifiers {
            alt: true,
            ..Default::default()
        },
    );
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-0").is_some());
    cx.simulate_input(" later");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    view.read_with(cx, |view, cx| {
        let pane = view.chats.pane("w1:p1").unwrap();
        assert_eq!(
            pane.composer.as_ref().unwrap().read(cx).text(),
            "Commit later"
        );
    });
}

fn assert_no_prompt(stream: &mut Peer) {
    stream
        .reader
        .set_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    loop {
        match read_frame::<_, ClientMessage>(stream) {
            Ok(Some(ClientMessage::Command {
                command: Command::Prompt { .. },
                ..
            })) => panic!("unexpected prompt"),
            Ok(Some(_)) => {}
            Err(sheprd_chat_protocol::Error::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return;
            }
            other => panic!("unexpected peer state: {other:?}"),
        }
    }
}

fn stopped(text: &str, files: usize) -> ServerMessage {
    let prompt = Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            text: text.into(),
            files,
            guest: None,
            note: None,
        },
    };
    snapshot(
        cursor(1, 0),
        vec![
            prompt,
            super::turn(2, sheprd_chat_protocol::TurnEnd::Cancelled),
        ],
    )
}

#[gpui::test]
fn editing_a_stopped_prompt_focuses_an_unsent_draft(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, stopped("Fix 🦀\nthen test", 0), cx);
    poll(&view, &program, cx);
    let edit = cx.debug_bounds("chat-next-edit-prompt").unwrap().center();
    cx.simulate_click(edit, Modifiers::default());
    cx.simulate_input(" again");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    view.read_with(cx, |view, cx| {
        let pane = view.chats.pane("w1:p1").unwrap();
        assert_eq!(
            pane.composer.as_ref().unwrap().read(cx).text(),
            "Fix 🦀\nthen test again"
        );
        assert_eq!(pane.next.dismissed, Some(EntryId(2)));
    });
    assert_no_prompt(&mut stream);
}

#[gpui::test]
fn keeping_a_turn_stopped_dismisses_both_actions(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, stopped("Fix 🦀\nthen test", 0), cx);
    poll(&view, &program, cx);
    let dismiss = cx.debug_bounds("chat-next-dismiss").unwrap().center();
    cx.simulate_click(dismiss, Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    view.read_with(cx, |view, cx| {
        let pane = view.chats.pane("w1:p1").unwrap();
        assert!(pane.composer.as_ref().unwrap().read(cx).text().is_empty());
        assert_eq!(pane.next.dismissed, Some(EntryId(2)));
    });
    assert_no_prompt(&mut stream);
}

#[gpui::test]
fn an_attachment_only_stop_can_be_dismissed_without_sending(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, stopped("📎 image.png", 1), cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-edit-prompt").is_none());
    let dismiss = cx.debug_bounds("chat-next-dismiss").unwrap().center();
    cx.simulate_click(dismiss, Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    assert_no_prompt(&mut stream);
}

#[gpui::test]
fn typing_puts_the_continue_chip_away(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![handed_over(1, 2)];
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-0").is_some());
    assert!(cx.debug_bounds("chat-next-dismiss").is_none());
    cx.simulate_input("h");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
}

#[gpui::test]
fn no_chips_while_files_are_copying(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, offered(), cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_some());
    view.update(cx, |view, cx| {
        view.chats.panes_mut().next().unwrap().uploading = 1;
        cx.notify();
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
}

#[gpui::test]
fn a_shortcut_chip_sends_its_text_and_counts_a_use(cx: &mut TestAppContext) {
    // Another shortcut used once leads until this click's use counts.
    let mut list = ship();
    list.shortcuts.insert(
        0,
        TextShortcut {
            id: "carry-on".into(),
            title: "Carry on".into(),
            text: "Please continue".into(),
            uses: 1,
            pinned: false,
        },
    );
    cx.update(|cx| crate::text_shortcuts::Store::hold(cx, list));
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Done.\n::next shortcut:ship\n::next Ship it")];
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    poll(&view, &program, cx);
    let icon = cx
        .debug_bounds("chat-next-shortcut-0")
        .expect("shortcut icon");
    assert!(cx.debug_bounds("chat-next-1").is_some());
    assert!(cx.debug_bounds("chat-next-shortcut-1").is_none());
    cx.simulate_click(icon.center(), Modifiers::default());
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::Prompt { text, origin, .. },
            ..
        }) => {
            assert_eq!(text, "Commit, push, and open a PR");
            let hints = origin.expect("an origin").shortcuts;
            let ids: Vec<&str> = hints.iter().map(|hint| hint.id.as_str()).collect();
            // The agent hears the order this use makes.
            assert_eq!(ids, ["ship", "carry-on"]);
            assert_eq!(hints[0].title, "Ship it");
        }
        other => panic!("a prompt, got {other:?}"),
    }
    let uses = cx.update(|_, cx| {
        let list = crate::text_shortcuts::Store::current(cx);
        list.shortcuts
            .iter()
            .find(|shortcut| shortcut.id == "ship")
            .map(|shortcut| shortcut.uses)
    });
    assert_eq!(uses, Some(1));
}
