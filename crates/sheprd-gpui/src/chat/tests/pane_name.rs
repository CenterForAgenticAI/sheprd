use crate::chat::tests::{
    Program, agent, cursor,
    overlay::{attach_with, open, poll},
    snapshot,
};
use gpui::TestAppContext;
use sheprd_client::{ConnectTarget, protocol::ClientShellPane};
use std::sync::Arc;

#[gpui::test]
fn parent_chat_title_only_compacts_beside_top_tabs(cx: &mut TestAppContext) {
    use crate::chat::{Error, Route, Surface, Target};
    use crate::config::HeaderLayout;
    use gpui::{px, size};
    use sheprd_chat_protocol::{EndpointId, ServerMessage};

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, cx| {
        let target = |id: &str| Target {
            endpoint: EndpointId::random(),
            existing: None,
            pane_id: id.into(),
            route: Route::Local,
            surface: Surface::Herdr,
        };
        let parent = target("w1:p1");
        let creator = parent.endpoint.chat_target();
        view.chats.reconcile(
            vec![parent, target("child")],
            std::time::Instant::now(),
            &mut |_, _, _| Err(Error::Closed),
        );
        let mut message = snapshot(cursor(1, 0), Vec::new());
        if let ServerMessage::Snapshot { transcript, .. } = &mut message {
            transcript.creator = Some(creator);
            transcript.creator_thread = Some(sheprd_chat_protocol::thread::CreatorThread {
                id: sheprd_chat_protocol::thread::ThreadId::random(),
                title: Some("Parent task".into()),
            });
        }
        let child = view.chats.pane_mut("child").unwrap();
        child.session.receive(super::welcome()).unwrap();
        child.session.receive(message).unwrap();
        let live = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        live.agents[0].title = Some("Parent task".into());
        live.focused_pane_id = Some("child".into());
        cx.notify();
    });
    cx.simulate_resize(size(px(1200.), px(600.)));
    for (position, layout, title) in [
        ("top", HeaderLayout::OneRow, false),
        ("bottom", HeaderLayout::OneRow, true),
        ("top", HeaderLayout::TwoRows, true),
    ] {
        view.update(cx, |view, cx| {
            view.settings.shared = Some(
                crate::herdr_settings::Settings::parse_text(&format!(
                    "[ui]\ntab_bar_position = '{position}'"
                ))
                .unwrap(),
            );
            view.config.header_layout = layout;
            cx.notify();
        });
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        assert!(cx.debug_bounds("titlebar-origin-id").is_some());
        assert_eq!(
            cx.debug_bounds("titlebar-origin-title").is_some(),
            title,
            "{position} {layout:?}"
        );
    }
    // The creator closed: the chip still says there was one, and opens nothing.
    view.update(cx, |view, cx| {
        let child = view.chats.pane("child").unwrap().target.clone();
        view.chats
            .reconcile(vec![child], std::time::Instant::now(), &mut |_, _, _| {
                Err(Error::Closed)
            });
        cx.notify();
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let chip = cx.debug_bounds("titlebar-origin").unwrap();
    assert!(cx.debug_bounds("titlebar-origin-title").is_some());
    cx.simulate_click(chip.center(), gpui::Modifiers::default());
    view.update(cx, |view, _| assert!(view.pending_navigation.is_none()));
}

#[gpui::test]
fn chat_header_tracks_pane_renames_and_clearing(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Ready.")]),
        cx,
    );
    super::overlay::expand_header(&view, &program, cx);
    for (label, expected) in [
        (Some("First task"), Some("First task")),
        (Some("  Second task\u{202e}  "), Some("Second task")),
        (Some("  "), None),
        (None, None),
    ] {
        view.update(cx, |view, cx| {
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            let agent = &mut snapshot.agents[0];
            agent.title = None;
            snapshot.panes = vec![ClientShellPane {
                pane_id: agent.pane_id.clone(),
                workspace_id: agent.workspace_id.clone(),
                tab_id: agent.tab_id.clone(),
                label: label.map(str::to_owned),
                cwd: None,
                foreground_cwd: None,
                focused: true,
                right_click_passthrough: false,
            }];
            let chat = view.chats.panes().next().unwrap();
            assert_eq!(view.chat_pane_name(chat, cx).as_deref(), expected);
            cx.notify();
        });
        poll(&view, &program, cx);
        assert_eq!(
            cx.debug_bounds("chat-pane-name").is_some(),
            expected.is_some()
        );
        assert!(cx.debug_bounds("chat-agent").is_some());
    }
}
