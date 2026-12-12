//! The window's side of signing a chat's agent in (`view::sign_in`):
//! starting and cancelling the login, sending the code it asks for, and
//! opening its page, with the one-time code copied, once the login gives it.

use super::super::{chats::ChatPane, view::sign_in::wants_code};
use crate::{SheprdWindow, multiline_input::MultilineInput};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{AuthState, Command};

/// What to do for a sign-in started here once the transcript moves on.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::chat) enum Next {
    /// Still starting; the page is not known yet.
    Wait,
    /// Open `url`, copying `code` first when the page asks for one.
    Open { url: String, code: Option<String> },
    /// The sign-in finished, failed, or went another way: stop watching.
    Forget,
}

/// What a sign-in started here with `method` does next, given `pane`'s
/// transcript.
pub(in crate::chat) fn next(pane: &ChatPane, method: &str) -> Next {
    let Some(auth) = pane.session.transcript().auth.as_ref() else {
        return Next::Forget;
    };
    match &auth.state {
        AuthState::InProgress {
            method_id,
            url,
            user_code,
            ..
        } if method_id == method => match url {
            Some(url) => Next::Open {
                url: url.clone(),
                code: user_code.clone(),
            },
            None => Next::Wait,
        },
        // The program answers a start with progress; until then the card
        // still shows the methods.
        AuthState::Required { .. } => Next::Wait,
        AuthState::InProgress { .. } | AuthState::Failed { .. } => Next::Forget,
    }
}

impl SheprdWindow {
    /// Starts signing in with `method`; its page opens here once known.
    pub(in crate::chat) fn chat_start_sign_in(
        &mut self,
        pane_id: &str,
        method: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.sign_in_here = Some(method.to_owned());
        }
        self.chat_send(
            pane_id,
            Command::StartAuth {
                method_id: method.to_owned(),
            },
            cx,
        );
    }

    pub(in crate::chat) fn chat_cancel_sign_in(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.sign_in_here = None;
        }
        self.chat_send(pane_id, Command::CancelAuth, cx);
    }

    /// Opens the page of each sign-in started here once its login gives
    /// one, copying the code to enter there.
    pub(in crate::chat) fn open_chat_sign_in_pages(&mut self, cx: &mut Context<Self>) {
        let mut open = Vec::new();
        for pane in self.chats.panes_mut() {
            let Some(method) = pane.sign_in_here.as_deref() else {
                continue;
            };
            match next(pane, method) {
                Next::Wait => {}
                Next::Forget => pane.sign_in_here = None,
                Next::Open { url, code } => {
                    pane.sign_in_here = None;
                    open.push((url, code));
                }
            }
        }
        for (url, code) in open {
            if let Some(code) = code {
                cx.write_to_clipboard(ClipboardItem::new_string(code));
            }
            cx.open_url(&url);
        }
    }

    /// Sends the composer's text to the sign-in when it asked for a code or
    /// key, clearing the composer; `false` when it did not ask.
    pub(super) fn submit_chat_sign_in_code(
        &mut self,
        pane_id: &str,
        input: &Entity<MultilineInput>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.chats.pane(pane_id).is_some_and(wants_code) {
            return false;
        }
        let value = input.read(cx).text().trim().to_owned();
        if value.is_empty() {
            return true;
        }
        self.chat_send(pane_id, Command::SubmitAuthCode { value }, cx);
        if self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.error.is_none())
        {
            input.update(cx, |input, cx| input.clear(cx));
        }
        true
    }
}
