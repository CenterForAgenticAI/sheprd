#![allow(clippy::unwrap_used)]
//! Notes for a Sheprd chat reach it as its next prompt, through the
//! window's own connection to the chat, rather than typed into its terminal.

use super::*;
use crate::{
    chat::{Route, Surface, Target},
    sidebar::layout_tests::fixture_window,
};
use gpui::TestAppContext;
use sheprd_chat_protocol::{ClientMessage, Command, EndpointId};

const ENDPOINT: &str = "0123456789abcdef0123456789abcdef";

fn chat(pane: &str, surface: Surface) -> Target {
    Target {
        existing: None,
        endpoint: ENDPOINT.parse::<EndpointId>().unwrap(),
        pane_id: pane.into(),
        route: Route::Local,
        surface,
    }
}

/// The window has `target`'s chat, not yet connected: its commands wait to
/// be sent with the connection.
fn with_chat(view: &mut SheprdWindow, target: Target) {
    view.chats
        .reconcile(vec![target], Instant::now(), &mut |_, _, _| {
            Err(crate::chat::Error::Start(
                crate::chat::StartError::ProgramUnknown,
            ))
        });
}

/// The prompts the chat in `pane` was sent.
fn prompts(view: &mut SheprdWindow, pane: &str) -> Vec<String> {
    view.chats
        .pane_mut(pane)
        .unwrap()
        .session
        .resend()
        .into_iter()
        .filter_map(|message| match message {
            ClientMessage::Command {
                command: Command::Prompt { text, .. },
                ..
            } => Some(text),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_chat_in_a_herdr_pane_gets_notes_as_its_next_prompt(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, cx| {
        with_chat(view, chat("w0:p1", Surface::Herdr));
        let scope = crate::browser::scope(&view.endpoints[view.selected_endpoint]);
        let target = FeedbackKey {
            scope,
            pane_id: "w0:p1".into(),
        };
        let delivered = view.deliver_notes(Some(target), "Picked: B\n".into(), None, None, cx);
        assert_eq!(delivered, Delivered::Agent);
        assert_eq!(prompts(view, "w0:p1"), ["Picked: B\n"]);
        // Nothing waits to be typed into the chat's terminal.
        assert_eq!(view.deliveries.len(), 0);
    });
}

#[gpui::test]
fn a_chat_of_another_daemon_is_not_prompted(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, cx| {
        with_chat(view, chat("w0:p1", Surface::Herdr));
        // The same pane ID under another daemon names another pane.
        let _ = view.deliver_notes(Some(key("w0:p1")), "Note".into(), None, None, cx);
        assert!(prompts(view, "w0:p1").is_empty());
    });
}
