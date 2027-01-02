//! The chat view in a headless window: drawn over its pane only for a local
//! daemon, typed into instead of the terminal, and turned back to the
//! terminal and again.

use super::*;
use crate::{
    SheprdWindow,
    chat::{link::Link, view::pane_bounds},
    sidebar::layout_tests::{fixture_window, full_draw},
    window::MockPeer,
};
use gpui::{ClipboardItem, Entity, ExternalPaths, Modifiers, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::Command;
use sheprd_client::{
    ConnectTarget,
    protocol::{ClientMessage as HerdrMessage, ClientPaneInputEvent},
};
use std::sync::Arc;

const ENDPOINT: &str = "0123456789abcdef0123456789abcdef";

pub(super) fn open(
    cx: &mut TestAppContext,
    target: ConnectTarget,
) -> (Entity<SheprdWindow>, MockPeer, &mut VisualTestContext) {
    open_advertising(cx, target, &[])
}

/// [`open`] against a daemon that also takes `methods`.
pub(super) fn open_advertising<'a>(
    cx: &'a mut TestAppContext,
    target: ConnectTarget,
    methods: &[&str],
) -> (Entity<SheprdWindow>, MockPeer, &'a mut VisualTestContext) {
    let peer = MockPeer::advertising(methods);
    // Chats here may dictate and talk; the composer hides both otherwise.
    cx.update(|cx| crate::voice::setup::set(true, cx));
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.acp_chats = true;
        peer.prepare(&mut view, cx);
        view.endpoints[0].connection.target = target;
        view.live.local_daemon_peer = true;
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        // Notification overlays have their own tests and would intercept chat
        // pointer events in this fixture, especially in a narrow window.
        snapshot.product_announcement = None;
        snapshot.config_diagnostic = None;
        snapshot.agents[0].tokens = vec![(sheprd_chat_protocol::TOKEN.into(), ENDPOINT.into())];
        window.focus(&view.focus, cx);
        view
    });
    (view, peer, cx)
}

/// Inspect the original tool card in its folded state for layout and output tests.
pub(super) fn show_tool_card(
    view: &Entity<SheprdWindow>,
    program: &Program,
    id: u64,
    cx: &mut VisualTestContext,
) {
    view.update(cx, |view, cx| {
        let chat = view.chats.pane_mut("w1:p1").unwrap();
        chat.tool_pane.inspected = Some(EntryId(id));
        chat.refresh_text();
        chat.remeasure(EntryId(id));
        cx.notify();
    });
    poll(view, program, cx);
}

/// Scroll the queue margin so the message or editor doesn't consume the wheel.
pub(super) fn scroll_queue_to_bottom(cx: &mut VisualTestContext, area: gpui::Bounds<gpui::Pixels>) {
    use gpui::{ScrollDelta, ScrollEvent, point, px};
    cx.simulate_event(ScrollEvent {
        position: point(area.left() + px(4.), area.center().y),
        delta: ScrollDelta::Pixels(point(px(0.), px(-800.))),
        ..Default::default()
    });
}

/// Polls the window's chats, connecting them to `program`.
pub(super) fn poll(view: &Entity<SheprdWindow>, program: &Program, cx: &mut VisualTestContext) {
    let path = program.path.clone();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_chats_with(
                &mut |_, since, resend| Link::start(path.clone(), since, resend),
                window,
                cx,
            );
        });
        full_draw(window, cx).clear(cx);
    });
}

fn attach(view: &Entity<SheprdWindow>, program: &Program, cx: &mut VisualTestContext) -> Peer {
    attach_with(
        view,
        program,
        snapshot(cursor(1, 0), vec![agent(1, "Ready.")]),
        cx,
    )
}

/// Attaches the chat over the fixture's pane to `program`, which greets it
/// with `snapshot`.
pub(super) fn attach_with(
    view: &Entity<SheprdWindow>,
    program: &Program,
    snapshot: ServerMessage,
    cx: &mut VisualTestContext,
) -> Peer {
    poll(view, program, cx);
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    send(&mut stream, &snapshot);
    wait_until(|| {
        poll(view, program, cx);
        cx.debug_bounds("chat-view").is_some()
            && !view.read_with(cx, |window, _| window.chat_rail_pending())
    });
    stream
}

/// Exercise the disclosure rather than reaching into the pane's UI state.
pub(super) fn expand_header(
    view: &Entity<SheprdWindow>,
    program: &Program,
    cx: &mut VisualTestContext,
) {
    let toggle = cx.debug_bounds("chat-header-actions").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    poll(view, program, cx);
    assert!(cx.debug_bounds("chat-header").is_some());
}

/// Connections are not people: remote control holds one to every chat.
#[gpui::test]
fn the_header_does_not_count_connections(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach(&view, &program, cx);
    let alone = cx.debug_bounds("titlebar-chat").unwrap();
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Clients { count: 2 },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .panes()
                .any(|chat| chat.session.transcript().clients == 2)
        })
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("titlebar-chat").unwrap(), alone);
}

#[gpui::test]
fn a_shared_chats_live_pill_opens_its_popover(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let config = crate::config::RemoteConfig {
        enabled: true,
        ..Default::default()
    };
    cx.update(|_, cx| {
        crate::remote::Supervisor::fixture(cx, config.clone(), |_, _| {
            Ok(sheprd_remote_control::control::Response::Done)
        });
    });
    view.update(cx, |view, _| view.config.remote = config);
    let program = Program::new();
    let _stream = attach(&view, &program, cx);
    assert!(cx.debug_bounds("chat-share-live").is_none());
    cx.update(|_, cx| {
        let later = crate::remote::now_ms() + 60_000;
        crate::remote::Supervisor::share_started(cx, "w1:p1", uuid::Uuid::nil(), later, true);
    });
    view.update(cx, |_, cx| cx.notify());
    poll(&view, &program, cx);
    let pill = cx.debug_bounds("chat-share-live").unwrap();
    cx.simulate_click(pill.center(), Modifiers::default());
    poll(&view, &program, cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(crate::menu::Page::ShareLive));
    });
    let panel = cx.debug_bounds("menu-panel").unwrap();
    assert!(panel.top() >= pill.bottom(), "{panel:?} {pill:?}");
}

fn chat_with_thread(id: sheprd_chat_protocol::thread::ThreadId) -> ServerMessage {
    use sheprd_chat_protocol::{Agent, thread::Thread};
    let mut transcript = Transcript::new("Claude");
    transcript.thread = Some(Thread::new(id, Agent::Claude));
    transcript.status = Status::Idle;
    transcript.entries.push(agent(1, "Private reply"));
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn a_link_from_another_desktop_uses_this_windows_host_and_pane(cx: &mut TestAppContext) {
    use crate::{NavigationTarget, chat::screen_link::parse};
    use sheprd_chat_protocol::thread::ThreadId;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let id = ThreadId::random();
    let _stream = attach_with(&view, &program, chat_with_thread(id), cx);
    view.read_with(cx, |view, _| {
        let resolve = |url: &str| view.scoped_destination(parse(url).unwrap());
        let source = "sheprd://chat/core:t7?on=ssh:studio";
        assert_eq!(
            resolve(&format!(
                "sheprd://chat-thread/core:t7?on=ssh:studio&thread={id}"
            )),
            Some((
                view.endpoints[0].id.clone(),
                NavigationTarget::Pane("w1:p1".into())
            ))
        );
        assert_eq!(
            resolve(source),
            Some((
                "ssh:studio".into(),
                NavigationTarget::Pane("core:t7".into())
            ))
        );
        let missing = ThreadId::random();
        assert!(
            resolve(&format!(
                "sheprd://chat-thread/w1:p1?on=local&thread={missing}"
            ))
            .is_none()
        );
    });
}

#[gpui::test]
fn copying_either_header_keeps_the_source_thread_and_draft(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::thread::ThreadId;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let id = ThreadId::random();
    let _stream = attach_with(&view, &program, chat_with_thread(id), cx);
    cx.simulate_input("Draft");
    for expanded in [false, true] {
        if expanded {
            expand_header(&view, &program, cx);
        }
        let button = cx.debug_bounds("chat-copy-link").unwrap();
        cx.simulate_click(button.center(), Modifiers::default());
        poll(&view, &program, cx);
        let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
        assert!(copied.starts_with("[Sheprd chat](sheprd://chat-thread/w1:p1?on="));
        assert!(copied.ends_with(&format!("&thread={id})")));
        assert!(!copied.contains("Private reply"));
        assert!(!copied.contains("Draft"));
        view.read_with(cx, |view, cx| {
            let pane = view.chats.pane("w1:p1").unwrap();
            assert_eq!(pane.composer.as_ref().unwrap().read(cx).text(), "Draft");
        });
    }
}

#[gpui::test]
fn a_local_chat_pane_is_drawn_over_its_cells(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach(&view, &program, cx);
    let chat = cx.debug_bounds("chat-view").unwrap();
    let outer = cx.debug_bounds("terminal").unwrap();
    let terminal = view.read_with(cx, |view, _| view.bounds);
    let pane = pane_bounds(
        sheprd_client::protocol::SurfaceRect {
            x: 0,
            y: 0,
            width: 80,
            height: 24,
        },
        view.read_with(cx, |view, _| view.cell_width),
        view.read_with(cx, |view, _| view.config.terminal.line_height()),
    );
    // A top-edge chat extends into `bottom_rows`'s top remainder so it sits
    // flush with `#terminal`'s top while its bottom stays aligned to its rows.
    assert_eq!(chat.left(), terminal.left() + pane.left());
    assert_eq!(chat.top(), outer.top());
    assert_eq!(chat.size.width, pane.size.width);
    assert_eq!(chat.bottom(), terminal.top() + pane.bottom());
    assert!(cx.debug_bounds("chat-header").is_none());
    assert!(cx.debug_bounds("chat-header-actions").is_some());
    assert!(cx.debug_bounds("chat-share").is_some());
    expand_header(&view, &program, cx);
    assert!(cx.debug_bounds("chat-agent").is_some());
    let toggle = cx.debug_bounds("chat-header-actions").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-header").is_none());
    view.update(cx, |view, cx| {
        view.config.header_layout = crate::config::HeaderLayout::TwoRows;
        cx.notify();
    });
    poll(&view, &program, cx);
    let bar = cx.debug_bounds("titlebar").unwrap();
    assert!(bar.contains(&cx.debug_bounds("chat-header-actions").unwrap().center()));
    assert!(cx.debug_bounds("chat-header").is_none());
}

#[gpui::test]
fn an_ssh_daemons_chat_is_dialled_over_ssh_and_keeps_its_terminal_until_it_answers(
    cx: &mut TestAppContext,
) {
    let (view, _peer, cx) = open(
        cx,
        ConnectTarget::Ssh {
            target: "host".into(),
            session: "default".into(),
        },
    );
    let mut routes = Vec::new();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_chats_with(
                &mut |target, _, _| {
                    routes.push(target.route.clone());
                    Err(Error::Closed)
                },
                window,
                cx,
            );
        });
        full_draw(window, cx).clear(cx);
    });
    assert_eq!(routes, [Route::Ssh("host".into())]);
    assert!(cx.debug_bounds("chat-view").is_none());
}

#[gpui::test]
fn typing_goes_to_the_chat_not_the_terminal(cx: &mut TestAppContext) {
    let (view, mut peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach(&view, &program, cx);
    assert!(cx.update(|window, cx| view.read(cx).chat_focused(window, cx)));
    cx.simulate_input("first");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second");
    cx.simulate_keystrokes("enter");
    let Some(ClientMessage::Command { command, .. }) = read(&mut stream) else {
        panic!("a command");
    };
    assert_eq!(
        command,
        Command::Prompt {
            origin: Some(TYPED_HERE),
            text: "first\nsecond".into(),
            attachments: Vec::new(),
        }
    );
    // Nothing reached the pane: the next pane input is the sentinel.
    view.read_with(cx, |view, _| {
        crate::connection::ConnectionBridge::send_input(
            view.endpoints[0].connection.handle.as_ref().unwrap(),
            &view.live.snapshot.as_ref().unwrap().boot_id,
            &crate::terminal::InputTarget::Pane("w1:p1".into()),
            ClientPaneInputEvent::TextCommit("sentinel".into()),
        )
        .unwrap();
    });
    loop {
        if let HerdrMessage::ClientShellPaneInput { events, .. } = peer.receive() {
            assert_eq!(
                events,
                [ClientPaneInputEvent::TextCommit("sentinel".into())]
            );
            break;
        }
    }
}

#[gpui::test]
fn the_terminal_can_be_shown_instead_and_back(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach(&view, &program, cx);
    expand_header(&view, &program, cx);
    let button = cx.debug_bounds("chat-terminal").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-view").is_none());
    assert!(!cx.update(|window, cx| view.read(cx).chat_focused(window, cx)));
    let switch = cx.debug_bounds("chat-switch").unwrap();
    cx.simulate_click(switch.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-view").is_some());
}

#[gpui::test]
fn a_read_only_overlay_blocks_keys_paste_and_file_drops_until_switched_back(
    cx: &mut TestAppContext,
) {
    let (view, mut peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = snapshot(cursor(1, 0), vec![agent(1, "Live transcript")]);
    if let ServerMessage::Snapshot { transcript, .. } = &mut transcript {
        transcript.read_only = true;
    }
    let _stream = attach_with(&view, &program, transcript, cx);
    assert!(cx.debug_bounds("chat-read-only").is_some());
    assert!(cx.update(|window, cx| {
        let view = view.read(cx);
        view.chat_focused(window, cx) && !view.focus.is_focused(window)
    }));
    let chat = cx.debug_bounds("chat-view").unwrap();
    cx.simulate_click(chat.center(), Modifiers::default());
    cx.simulate_input("do not send");
    cx.simulate_keystrokes("enter ctrl-c");
    cx.write_to_clipboard(ClipboardItem::new_string("do not paste\n".into()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-shift-v"
    });
    cx.dispatch_action(crate::actions::Paste);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.drop_terminal_files(
                &ExternalPaths(vec!["/work/notes.md".into()].into()),
                window,
                cx,
            );
        });
    });
    view.update(cx, |view, _| {
        let pane = view.chats.pane_mut("w1:p1").unwrap();
        assert!(pane.session.resend().is_empty());
        assert!(pane.attachments.is_empty());
        assert_eq!(pane.uploading, 0);
    });

    let target = view.read_with(cx, |view, _| {
        view.chats.pane("w1:p1").unwrap().target.clone()
    });
    let button = cx.debug_bounds("chat-reply-terminal").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-view").is_none());
    assert!(cx.update(|window, cx| {
        let view = view.read(cx);
        !view.chat_focused(window, cx) && view.focus.is_focused(window)
    }));
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane("w1:p1").unwrap();
        assert_eq!(pane.target, target);
        assert_eq!(
            pane.session.transcript().entries,
            [agent(1, "Live transcript")]
        );
    });

    // A real daemon peer proves no key, text, or clipboard event preceded
    // this sentinel, including the reply button and paths that bypass
    // Session::submit entirely. A terminal draft therefore stays untouched.
    view.read_with(cx, |view, _| {
        crate::connection::ConnectionBridge::send_input(
            view.endpoints[0].connection.handle.as_ref().unwrap(),
            &view.live.snapshot.as_ref().unwrap().boot_id,
            &crate::terminal::InputTarget::Pane("w1:p1".into()),
            ClientPaneInputEvent::TextCommit("sentinel".into()),
        )
        .unwrap();
    });
    loop {
        if let HerdrMessage::ClientShellPaneInput { events, .. } = peer.receive() {
            assert_eq!(
                events,
                [ClientPaneInputEvent::TextCommit("sentinel".into())]
            );
            break;
        }
    }

    let switch = cx.debug_bounds("chat-switch").unwrap();
    cx.simulate_click(switch.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.update(|window, cx| view.read(cx).chat_focused(window, cx)));
}
