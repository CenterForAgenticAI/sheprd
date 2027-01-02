//! A worktree's space takes the title its agent gives, and each prompt says
//! what the space is called.

use super::{
    overlay::{attach_with, poll},
    *,
};
use crate::{SheprdWindow, sidebar::layout_tests::fixture_window, window::MockPeer};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{
    Agent, Command, Space, SpaceTitle, Transcript,
    thread::{Thread, ThreadId},
};
use sheprd_client::{ConnectTarget, protocol::ClientShellWorktree};

const PANE: &str = "w1:p1";

struct Fixture<'a> {
    view: Entity<SheprdWindow>,
    peer: MockPeer,
    program: Program,
    stream: Peer,
    seq: u64,
    cx: &'a mut VisualTestContext,
}

impl<'a> Fixture<'a> {
    /// A window on a Herdr 1 worktree space called `label` with a chat.
    fn new(cx: &'a mut TestAppContext, linked: bool, label: &str, custom: bool) -> Self {
        let peer = MockPeer::advertising(&["workspace.rename"]);
        let (view, cx) = cx.add_window_view(|window, cx| {
            let mut view = fixture_window(window, cx);
            view.config.features.acp_chats = true;
            peer.prepare(&mut view, cx);
            view.endpoints[0].connection.target = ConnectTarget::Local;
            view.live.local_daemon_peer = true;
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.product_announcement = None;
            snapshot.config_diagnostic = None;
            snapshot.agents[0].tokens = vec![(
                sheprd_chat_protocol::TOKEN.into(),
                "0123456789abcdef0123456789abcdef".into(),
            )];
            snapshot.workspaces[0].worktree = Some(ClientShellWorktree {
                key: "/repo/.git".into(),
                label: "repo".into(),
                is_linked_worktree: linked,
            });
            window.focus(&view.focus, cx);
            view
        });
        let program = Program::new();
        let stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
        let mut fixture = Self {
            view,
            peer,
            program,
            stream,
            seq: 0,
            cx,
        };
        fixture.call(label, custom);
        fixture
    }

    /// The daemon says the space is called `label`.
    fn call(&mut self, label: &str, custom: bool) {
        self.view.update(self.cx, |view, _| {
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.workspaces[0].label = label.into();
            snapshot.workspaces[0].custom_label = custom;
        });
        self.tick();
    }

    fn tick(&mut self) {
        poll(&self.view, &self.program, self.cx);
        self.view
            .update(self.cx, |view, cx| view.poll_auto_rename_spaces(cx));
        self.cx.run_until_parked();
    }

    /// The chat's agent gives `title`, asked to replace `over`.
    fn title(&mut self, title: &str, over: Option<&str>) {
        self.seq += 1;
        let at = cursor(1, self.seq);
        send(&mut self.stream, &giving(at, title, over));
        wait_until(|| {
            self.tick();
            self.view.read_with(self.cx, |view, _| {
                view.chats.pane(PANE).unwrap().session.since() == Some(at)
            })
        });
        self.tick();
    }

    fn space(&mut self) -> Option<Space> {
        self.view.read_with(self.cx, |view, _| {
            view.chats.pane(PANE).unwrap().space.clone()
        })
    }

    fn assert_renamed(&mut self, label: &str) {
        let request = self.peer.request();
        assert_eq!(request["method"], "workspace.rename");
        assert_eq!(request["params"]["label"], label);
        // The client sends one request at a time.
        let id = request["id"].as_str().unwrap();
        let boot = self.view.read_with(self.cx, |view, _| {
            view.live.snapshot.as_ref().unwrap().boot_id.clone()
        });
        let answer = serde_json::json!({"id": id, "result": {}});
        self.peer.respond(&boot, id, &answer);
    }

    /// Nothing was asked of the daemon: a marker is the next request.
    fn assert_not_renamed(&mut self) {
        self.view.update(self.cx, |view, _| {
            let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
            let handle = view.endpoints[0].connection.handle.as_ref().unwrap();
            handle
                .request(
                    &boot,
                    sheprd_client::Method::WorkspaceRename,
                    serde_json::json!({"workspace_id": "w1", "label": "marker"}),
                )
                .unwrap();
        });
        self.assert_renamed("marker");
    }
}

impl Fixture<'_> {
    fn offered(&mut self) -> Option<(String, String)> {
        self.view.read_with(self.cx, |view, _| {
            let offer = view.space_title_offer(PANE)?;
            Some((offer.name().to_owned(), offer.title().to_owned()))
        })
    }

    fn click(&mut self, button: &'static str) {
        self.tick();
        let button = self.cx.debug_bounds(button).expect(button);
        self.cx
            .simulate_click(button.center(), gpui::Modifiers::default());
        // Gone at once, before the daemon answers.
        assert_eq!(self.offered(), None);
        self.cx.run_until_parked();
        assert!(self.cx.debug_bounds("chat-space-offer").is_none());
    }
}

/// A chat, at `at`, whose agent gave `title`, asked to replace `over`.
fn giving(at: Cursor, title: &str, over: Option<&str>) -> ServerMessage {
    let mut thread = Thread::new(ThreadId::random(), Agent::Claude);
    thread.space_title = Some(SpaceTitle {
        title: title.into(),
        over: over.map(str::to_owned),
    });
    ServerMessage::Snapshot {
        cursor: at,
        transcript: Box::new(Transcript {
            status: Status::Idle,
            thread: Some(thread),
            ..Transcript::new("Claude")
        }),
    }
}

fn named(title: &str) -> Option<Space> {
    Some(Space::Named {
        title: title.into(),
    })
}

fn titled(title: &str) -> Option<Space> {
    Some(Space::Titled {
        title: title.into(),
    })
}

#[gpui::test]
fn a_new_worktree_takes_its_agents_title_and_later_ones(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "worktree-green-meadow-54ab", false);
    assert_eq!(test.space(), Some(Space::Unnamed));
    test.title("Fix login", None);
    test.assert_renamed("Fix login");
    test.call("Fix login", true);
    assert_eq!(test.space(), titled("Fix login"));

    // One meant to replace another title is not used.
    test.title("Stale title", Some("Something else"));
    test.assert_not_renamed();
    test.title("Write release notes", Some("Fix login"));
    test.assert_renamed("Write release notes");
}

#[gpui::test]
fn a_name_the_person_gave_is_replaced_only_when_they_take_the_offer(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "My space", true);
    assert_eq!(test.space(), named("My space"));
    // A first title, asked for before the person named the space.
    test.title("Fix login", None);
    assert_eq!(test.offered(), None);

    test.title("Fix login", Some("My space"));
    let offer = ("My space".to_owned(), "Fix login".to_owned());
    assert_eq!(test.offered(), Some(offer));
    test.assert_not_renamed();

    test.click("chat-space-offer-rename");
    test.assert_renamed("Fix login");
    test.tick();
    assert_eq!(
        test.offered(),
        None,
        "not again while the daemon renames it"
    );
    test.call("Fix login", true);
    assert_eq!(test.space(), titled("Fix login"));
    assert_eq!(test.offered(), None);
}

#[gpui::test]
fn a_refused_offer_is_the_last_one(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "My space", true);
    test.title("Fix login", Some("My space"));
    test.click("chat-space-offer-keep");
    test.tick();
    assert_eq!(test.space(), Some(Space::Kept));
    test.title("Write release notes", Some("My space"));
    assert_eq!(test.offered(), None);

    // Nor under another name, or after a restart.
    test.call("My other space", true);
    test.title("Write release notes", Some("My other space"));
    assert_eq!(test.offered(), None);
    test.view
        .update(test.cx, |view, cx| view.restart_naming_for_test(cx));
    test.tick();
    assert_eq!(test.space(), Some(Space::Kept));
    assert_eq!(test.offered(), None);
    test.assert_not_renamed();
}

/// A space renamed while none of its chats is open keeps its refusal.
#[gpui::test]
fn a_refusal_follows_a_rename_without_a_chat(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "My space", true);
    test.title("Fix login", Some("My space"));
    test.click("chat-space-offer-keep");
    let rename = |test: &mut Fixture<'_>, label: &str| {
        test.view.update(test.cx, |view, cx| {
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.workspaces[0].label = label.into();
            let chats = std::mem::take(&mut view.chats);
            view.poll_auto_rename_spaces(cx);
            view.chats = chats;
        });
    };
    rename(&mut test, "Closed and renamed");
    test.view
        .update(test.cx, |view, cx| view.restart_naming_for_test(cx));
    // Again after the restart, before a chat of it opens.
    rename(&mut test, "Closed and renamed");
    rename(&mut test, "Renamed again");
    test.view
        .update(test.cx, |view, cx| view.restart_naming_for_test(cx));
    test.tick();
    assert_eq!(test.space(), Some(Space::Kept));
}

#[gpui::test]
fn an_offer_stays_when_the_space_cannot_be_renamed(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "My space", true);
    test.title("Fix login", Some("My space"));
    test.view.update(test.cx, |view, cx| {
        let offer = view.space_title_offer(PANE).cloned().unwrap();
        view.endpoints[0].connection.handle = None;
        view.take_space_title(PANE, &offer, cx);
        assert!(view.local_error.is_some());
        assert_eq!(view.space_title_offer(PANE), Some(&offer));
    });
}

#[gpui::test]
fn after_a_manual_rename_titles_are_only_offered(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "worktree-green-meadow-54ab", false);
    test.title("Fix login", None);
    test.assert_renamed("Fix login");
    test.view.update(test.cx, |view, cx| {
        let endpoint = view.endpoints[0].id.clone();
        let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
        view.note_manual_herdr_rename(&endpoint, &boot, "w1", cx);
    });
    test.call("My space", true);
    assert_eq!(test.space(), named("My space"));
    test.title("Write release notes", Some("My space"));
    test.assert_not_renamed();
    test.click("chat-space-offer-rename");
    test.assert_renamed("Write release notes");
    test.call("Write release notes", true);
    assert_eq!(test.space(), titled("Write release notes"));
}

#[gpui::test]
fn a_main_checkout_keeps_its_name(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, false, "repo", false);
    assert_eq!(test.space(), Some(Space::Kept));
    test.title("Fix login", None);
    test.assert_not_renamed();
}

/// The agent is told the name, so repeating it proves nothing.
#[gpui::test]
fn an_agent_cannot_claim_a_name_the_person_gave(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "My space", true);
    for over in [None, Some("My space")] {
        test.title("My space", over);
        assert_eq!(test.space(), named("My space"));
    }
    test.title("Fix login", Some("My space"));
    assert!(test.offered().is_some());
    test.assert_not_renamed();
}

#[gpui::test]
fn a_title_that_cannot_be_given_yet_is_given_later(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "worktree-green-meadow-54ab", false);
    let handle = test.view.update(test.cx, |view, _| {
        view.endpoints[0].connection.handle.take()
    });
    test.title("Fix login", None);
    test.view.update(test.cx, |view, _| {
        view.endpoints[0].connection.handle = handle;
    });
    test.cx.executor().advance_clock(Duration::from_secs(6));
    test.tick();
    test.assert_renamed("Fix login");
    // Once only.
    test.tick();
    test.assert_not_renamed();
}

/// Whatever its chats say, as the one that gave it may be gone.
#[gpui::test]
fn an_agents_name_is_known_after_a_restart_without_its_chat(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "worktree-green-meadow-54ab", false);
    test.title("Fix login", None);
    test.assert_renamed("Fix login");
    test.call("Fix login", true);
    test.view
        .update(test.cx, |view, cx| view.restart_naming_for_test(cx));
    // What this chat's agent said last does not tell.
    test.title("Something else", Some("Another"));
    assert_eq!(test.space(), titled("Fix login"));

    // Once the person types that very name, it is theirs.
    test.view.update(test.cx, |view, cx| {
        let endpoint = view.endpoints[0].id.clone();
        let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
        view.note_manual_herdr_rename(&endpoint, &boot, "w1", cx);
        view.restart_naming_for_test(cx);
    });
    test.tick();
    assert_eq!(test.space(), named("Fix login"));
}

/// With `[chat] auto_rename_spaces` off, as it is by default.
#[gpui::test]
fn a_closed_space_is_forgotten(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "worktree-green-meadow-54ab", false);
    test.view.update(test.cx, |view, _| {
        view.config.chat.auto_rename_spaces = false
    });
    test.title("Fix login", None);
    test.assert_renamed("Fix login");
    let known = |test: &mut Fixture<'_>| {
        test.cx
            .update(|_, cx| crate::naming::AutoRename::knows_titles_for_test(cx))
    };
    assert!(known(&mut test));
    test.view.update(test.cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot
            .workspaces
            .retain(|space| space.workspace_id != "w1");
    });
    test.view
        .update(test.cx, |view, cx| view.poll_auto_rename_spaces(cx));
    assert!(!known(&mut test));
}

#[gpui::test]
fn a_prompt_says_what_the_space_is_called(cx: &mut TestAppContext) {
    let mut test = Fixture::new(cx, true, "worktree-green-meadow-54ab", false);
    test.view.update(test.cx, |view, cx| {
        let pane = view.chats.pane_mut(PANE).unwrap();
        let origin = Some(pane.target.origin(cx));
        pane.send(Command::Prompt {
            text: "fix the login".into(),
            attachments: Vec::new(),
            origin,
        })
        .unwrap();
    });
    match read(&mut test.stream) {
        Some(ClientMessage::Command {
            command:
                Command::Prompt {
                    origin: Some(origin),
                    ..
                },
            ..
        }) => assert_eq!(origin.space, Some(Space::Unnamed)),
        other => panic!("expected the prompt, got {other:?}"),
    }
}

/// Herdr 2 and tmux spaces are the app's own, so it names them itself.
#[gpui::test]
fn a_kept_worktree_takes_its_agents_titles(cx: &mut TestAppContext) {
    use crate::browser::Store;
    use sheprd_vcs::git::Identity;

    let mut test = Fixture::new(cx, true, "repo", false);
    // A Herdr 1 space that cannot be renamed holds up no other.
    test.view.update(test.cx, |view, _| {
        view.endpoints[0].connection.handle = None;
    });
    test.title("Never given", None);
    let Fixture { view, cx, .. } = test;
    let terminal = sheprd_backend::TerminalId::new("t-title").unwrap();
    let (scope, space) = auto_rename_spaces::setup_kept_space_with_core_chat(
        &view,
        &terminal,
        "fedcba9876543210fedcba9876543210",
        cx,
    );
    let program = Program::new();
    poll(&view, &program, cx);
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    send(&mut stream, &giving(cursor(1, 1), "Fix login", None));
    // Until Git says whether it is a worktree, nothing is said or renamed.
    let core = |view: &SheprdWindow| {
        let mut panes = view.chats.panes();
        panes
            .find(|pane| pane.target.surface != Surface::Herdr)
            .map(|pane| {
                (
                    pane.session.since() == Some(cursor(1, 1)),
                    pane.space.clone(),
                )
            })
    };
    wait_until(|| {
        poll(&view, &program, cx);
        view.update(cx, |view, cx| view.poll_auto_rename_spaces(cx));
        view.read_with(cx, |view, _| core(view).is_some_and(|(given, _)| given))
    });
    view.read_with(cx, |view, _| assert_eq!(core(view), Some((true, None))));
    view.update(cx, |view, _| {
        view.core_terminals.seed_checkout(
            "/tmp/my-repo",
            Some(Identity {
                branch: Some("worktree/green-meadow-54ab".into()),
                key: "/repo/.git".into(),
                label: "repo".into(),
                linked: true,
                root: "/tmp/my-repo".into(),
            }),
        );
    });
    let shows = |label: &str, cx: &mut VisualTestContext| {
        wait_until(|| {
            poll(&view, &program, cx);
            view.update(cx, |view, cx| view.poll_auto_rename_spaces(cx));
            cx.update(|_, cx| {
                let kept = cx.global::<Store>().kept_workspace(&scope, &space);
                kept.is_some_and(|kept| kept.label == label)
            })
        });
    };
    shows("Fix login", cx);
    let next = giving(cursor(1, 2), "Write release notes", Some("Fix login"));
    send(&mut stream, &next);
    shows("Write release notes", cx);

    // Renamed by the remote control daemon while no window saw it.
    view.update(cx, |view, cx| view.restart_naming_for_test(cx));
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            store.name_kept(
                &scope,
                &space,
                "Named elsewhere",
                sheprd_session::NamedBy::Agent,
            )
        })
    });
    let next = giving(cursor(1, 3), "Ship it", Some("Named elsewhere"));
    send(&mut stream, &next);
    shows("Ship it", cx);

    // The person takes that very name for theirs, from a phone: no title
    // replaces it, now or after a restart.
    cx.update(|_, cx| Store::update(cx, |store| store.rename_kept(&scope, &space, "Ship it")));
    for (seq, restart) in [(4, false), (5, true)] {
        if restart {
            view.update(cx, |view, cx| view.restart_naming_for_test(cx));
        }
        let next = giving(cursor(1, seq), &format!("Not taken {seq}"), Some("Ship it"));
        send(&mut stream, &next);
        wait_until(|| {
            poll(&view, &program, cx);
            view.update(cx, |view, cx| view.poll_auto_rename_spaces(cx));
            view.read_with(cx, |view, _| {
                let mut panes = view.chats.panes();
                panes.any(|pane| pane.session.since() == Some(cursor(1, seq)))
            })
        });
        shows("Ship it", cx);
    }
}
