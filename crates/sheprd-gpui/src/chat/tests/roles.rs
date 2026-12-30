//! Roles in the chat: the composer's button and menu, and what the
//! conversation shows of the role each reply was written in.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::config::{ChatLayoutMode, TabLayoutMode};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Command, Role, Roles};
use sheprd_client::{ConnectTarget, roles::builtins};

fn role(id: &str) -> Role {
    let mut roles = builtins().into_iter().map(|kept| kept.brief.role);
    roles.find(|role| role.id == id).unwrap()
}

fn text(id: u64, person: bool) -> Entry {
    let text = "Look at the socket".to_owned();
    let kind = if person {
        EntryKind::User {
            guest: None,
            text,
            files: 0,
            note: None,
        }
    } else {
        EntryKind::Agent { text }
    };
    Entry {
        id: EntryId(id),
        kind,
    }
}

/// A chat with a question and an answer in each role, one after the other.
fn acting(roles: Option<Roles>) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = (1..=4).map(|id| text(id, id % 2 == 1)).collect();
    transcript.roles = roles;
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn next_command(stream: &mut Peer) -> Command {
    match read(stream) {
        Some(ClientMessage::Command { command, .. }) => command,
        other => panic!("a command, got {other:?}"),
    }
}

fn turn_on(view: &gpui::Entity<crate::SheprdWindow>, on: bool, cx: &mut gpui::VisualTestContext) {
    view.update(cx, |view, cx| {
        view.config.features.agent_roles = on;
        cx.notify();
    });
}

#[gpui::test]
fn turned_off_only_a_chat_in_a_role_has_the_button_to_end_it(cx: &mut TestAppContext) {
    assert!(!crate::config::Features::default().agent_roles);
    for acts in [false, true] {
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        let program = Program::new();
        let mut roles = Roles::default();
        roles.switch(acts.then(|| role("security-auditor")), None);
        let _stream = attach_with(&view, &program, acting(Some(roles)), cx);
        turn_on(&view, false, cx);
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-composer").is_some());
        let picker = cx.debug_bounds("chat-role-picker");
        assert_eq!(picker.is_some(), acts);
        if let Some(picker) = picker {
            cx.simulate_click(picker.center(), Modifiers::default());
            poll(&view, &program, cx);
            assert!(cx.debug_bounds("chat-menu-row-0").is_some());
            assert!(cx.debug_bounds("chat-menu-row-3").is_some());
            // Another role is not offered.
            assert!(cx.debug_bounds("chat-menu-row-1").is_none());
        }
    }
}

#[gpui::test]
fn the_menu_sends_the_whole_role_and_can_end_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, acting(Some(Roles::default())), cx);
    turn_on(&view, true, cx);
    poll(&view, &program, cx);
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let point = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(point, Modifiers::default());
        poll(&view, &program, cx);
    };
    click("chat-role-picker", cx);
    // No role comes first, then the built-in ones in their order.
    let auditor = builtins()
        .iter()
        .position(|kept| kept.brief.role.id == "security-auditor")
        .unwrap();
    assert_eq!(auditor, 2);
    click("chat-menu-row-3", cx);
    assert!(cx.debug_bounds("chat-menu").is_none());
    assert_eq!(
        next_command(&mut stream),
        Command::SetRole {
            role: Some(Box::new(builtins()[auditor].brief.clone())),
        }
    );
    let mut roles = Roles::default();
    roles.switch(Some(role("security-auditor")), Some(EntryId(4)));
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Roles { roles },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.panes().any(|pane| pane.role().is_some())
        })
    });
    click("chat-role-picker", cx);
    // The role in use shows everything it tells the agent.
    assert!(cx.debug_bounds("chat-role-instructions").is_some());
    click("chat-menu-row-0", cx);
    assert_eq!(next_command(&mut stream), Command::SetRole { role: None });
}

#[gpui::test]
fn a_program_that_takes_no_roles_offers_none(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, acting(None), cx);
    turn_on(&view, true, cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-composer").is_some());
    assert!(cx.debug_bounds("chat-role-picker").is_none());
}

#[gpui::test]
fn a_switch_is_marked_where_it_happened_in_every_layout(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut roles = Roles::default();
    roles.switch(Some(role("builder")), None);
    roles.switch(Some(role("security-auditor")), Some(EntryId(2)));
    let _stream = attach_with(&view, &program, acting(Some(roles)), cx);
    for layout in [
        ChatLayoutMode::Bubbles,
        ChatLayoutMode::Cards,
        ChatLayoutMode::Document,
        ChatLayoutMode::Terminal,
        ChatLayoutMode::Timeline,
    ] {
        view.update(cx, |view, cx| {
            view.config.chat.layout = layout;
            cx.notify();
        });
        poll(&view, &program, cx);
        assert!(
            cx.debug_bounds("chat-role-switch-3").is_some(),
            "{layout:?}"
        );
        // The role a conversation starts in replaced nothing.
        assert!(cx.debug_bounds("chat-role-switch-1").is_none());
    }
}

#[gpui::test]
fn a_tab_makes_room_for_its_agents_badge(cx: &mut TestAppContext) {
    use crate::{
        sidebar::Indicators,
        tab_layout::{Lead, TabShape, layout_for},
    };
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.read_with(cx, |view, _| {
        for mode in [TabLayoutMode::Classic, TabLayoutMode::Underline] {
            let width = |role| {
                let shape = TabShape {
                    lead: Lead::Status,
                    role,
                    zoomed: false,
                    muted: false,
                    locked: false,
                    selected: true,
                };
                let indicators = Indicators::new(
                    None,
                    crate::config::StatusIcons::default(),
                    false,
                    false,
                    &view.theme,
                );
                layout_for(mode).width(300., shape, &view.config.tabs, indicators)
            };
            assert!(width(true) > width(false), "{mode:?}");
        }
    });
}
