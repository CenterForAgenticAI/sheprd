//! A press in another chat's messages gives that chat's reader the keyboard
//! while Herdr still names the old pane focused: Cmd-C must copy its
//! selection, not reach the old pane's composer (#1712).

use super::*;
use crate::{
    SheprdWindow,
    chat::{Route, Surface, Target, chats::ChatPane, tests::overlay},
    state::SurfaceActivation,
};
use gpui::{Context, Entity, TestAppContext, VisualTestContext, Window};
use sheprd_client::ConnectTarget;

fn target(pane: &str, endpoint: &str) -> Target {
    Target {
        endpoint: endpoint.parse().unwrap(),
        existing: None,
        pane_id: pane.into(),
        route: Route::Local,
        surface: Surface::Herdr,
    }
}

/// Two chats side by side, Herdr's focus on the left one.
fn open(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    view.update(cx, |view, cx| {
        let targets = vec![
            target("w1:p1", "0123456789abcdef0123456789abcdef"),
            target("w1:p2", "fedcba9876543210fedcba9876543210"),
        ];
        view.chats
            .reconcile(targets, Instant::now(), &mut |_, _, _| Err(Error::Closed));
        for pane in view.chats.panes_mut() {
            pane.session.receive(welcome()).unwrap();
            pane.session
                .receive(snapshot(cursor(1, 0), vec![agent(1, "Reply")]))
                .unwrap();
            pane.text_focus = Some(cx.focus_handle());
        }
        let surface = Arc::make_mut(view.live.surface.as_mut().unwrap());
        let mut second = surface.panes[0].clone();
        second.pane_id = "w1:p2".into();
        surface.panes.push(second);
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.focused_pane_id = Some("w1:p1".into());
    });
    (view, cx)
}

/// The keyboard on `pane`'s transcript, and a focus change to it in flight.
fn read_in(
    view: &mut SheprdWindow,
    pane: &str,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) {
    let focus = view.chats.pane(pane).unwrap().text_focus.clone().unwrap();
    window.focus(&focus, cx);
    view.live.activation = Some(SurfaceActivation {
        request: "focus".into(),
        boot: view.live.snapshot.as_ref().unwrap().boot_id.clone(),
        revision: None,
        failed: false,
        focus: Some(crate::NavigationTarget::Pane(pane.into())),
        active: true,
    });
}

fn reading(view: &SheprdWindow, pane: &str, window: &Window) -> bool {
    view.chats
        .pane(pane)
        .is_some_and(|chat| ChatPane::reading(chat, window))
}

#[gpui::test]
fn a_selection_in_another_chat_keeps_the_keyboard_while_its_focus_lands(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            read_in(view, "w1:p2", window, cx);
            view.follow_chat_focus(window, cx);
            assert!(
                reading(view, "w1:p2", window),
                "Herdr has not answered yet: the reader keeps the keyboard"
            );
            // Once Herdr names the pane focused, its reader is the chat's
            // keyboard target as before (`focused_chat_handle`).
        })
    });
}

#[gpui::test]
fn a_failed_or_other_focus_change_takes_the_keyboard_back(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            read_in(view, "w1:p2", window, cx);
            view.live.activation.as_mut().unwrap().failed = true;
            view.follow_chat_focus(window, cx);
            assert!(!reading(view, "w1:p2", window), "the change failed");

            read_in(view, "w1:p2", window, cx);
            view.live.activation.as_mut().unwrap().focus =
                Some(crate::NavigationTarget::Pane("w1:p1".into()));
            view.follow_chat_focus(window, cx);
            assert!(!reading(view, "w1:p2", window), "headed elsewhere");

            read_in(view, "w1:p2", window, cx);
            view.live.activation = None;
            view.follow_chat_focus(window, cx);
            assert!(!reading(view, "w1:p2", window), "nothing in flight");
        })
    });
}
