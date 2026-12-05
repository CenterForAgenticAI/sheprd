#![allow(clippy::unwrap_used)]
//! Where "Send to agent" takes the notes, for an agent on each backend.

use super::*;
use crate::control::client::caller_from;
use sheprd_chat_protocol::Rejection;
use std::cell::RefCell;

/// The caller the environment `set` describes, as `send_notes` reads it.
fn caller_in(set: &[(&str, &str)]) -> Caller {
    caller_from(
        None,
        |name| {
            set.iter()
                .find(|(known, _)| *known == name)
                .map(|(_, value)| (*value).to_owned())
                .filter(|value| !value.is_empty())
        },
        None,
    )
}

/// What reached the chat and the app.
#[derive(Default)]
struct Heard {
    chat: RefCell<Option<(PathBuf, String)>>,
    app: RefCell<Option<Caller>>,
}

impl Heard {
    fn send(
        &self,
        chat: Option<pull_requests::Result<PathBuf>>,
        caller: Caller,
        chat_answer: pull_requests::Result<()>,
    ) -> crate::Result<NotesTo> {
        deliver(
            "Picked: B\n".into(),
            chat,
            caller,
            |chat, text| {
                *self.chat.borrow_mut() = Some((chat.to_owned(), text.to_owned()));
                chat_answer
            },
            |caller, text| {
                assert_eq!(text, "Picked: B\n");
                *self.app.borrow_mut() = Some(caller);
                Ok(NotesTo::Agent)
            },
        )
    }
}

fn chat_path() -> Option<pull_requests::Result<PathBuf>> {
    Some(Ok(PathBuf::from("/state/herdr/acp/chat.sock")))
}

#[test]
fn a_herdr_pane_agent_gets_them_through_the_app() {
    let heard = Heard::default();
    let caller = caller_in(&[("HERDR_PANE_ID", "w1:p2"), ("HERDR_WORKSPACE_ID", "w1")]);
    assert_eq!(heard.send(None, caller, Ok(())).unwrap(), NotesTo::Agent);
    let app = heard.app.take().unwrap();
    assert_eq!(app.pane_id.as_deref(), Some("w1:p2"));
    assert!(heard.chat.take().is_none());
}

#[test]
fn a_herdr_core_terminal_agent_gets_them_through_the_app() {
    let heard = Heard::default();
    // A terminal started from a Herdr pane inherits that pane's variables.
    let caller = caller_in(&[("HC_TERMINAL_ID", "t7"), ("HERDR_PANE_ID", "w1:p2")]);
    assert_eq!(heard.send(None, caller, Ok(())).unwrap(), NotesTo::Agent);
    let app = heard.app.take().unwrap();
    assert_eq!(app.terminal_id.as_deref(), Some("t7"));
    assert_eq!(app.pane_id, None);
}

#[cfg(feature = "tmux")]
#[test]
fn a_tmux_terminal_agent_gets_them_through_the_app() {
    let heard = Heard::default();
    let terminal =
        sheprd_backend::TerminalId::new("tmux-0123abcd-0123-4567-89ab-0123456789ab").unwrap();
    assert!(terminal.is_tmux(), "fixture id must name a tmux pane");
    let caller = caller_in(&[("SHEPRD_TERMINAL_ID", terminal.as_str())]);
    assert_eq!(heard.send(None, caller, Ok(())).unwrap(), NotesTo::Agent);
    let app = heard.app.take().unwrap();
    assert_eq!(app.terminal_id.as_deref(), Some(terminal.as_str()));
}

#[test]
fn a_chat_agent_gets_them_as_its_next_prompt_without_the_app() {
    // A chat in a Herdr pane, and one the chat recovered into a herdr-core
    // terminal, whose Herdr variables are blanked.
    for set in [
        &[("HERDR_PANE_ID", "w1:p2")][..],
        &[
            ("HERDR_PANE_ID", ""),
            ("HERDR_TAB_ID", ""),
            ("HERDR_WORKSPACE_ID", ""),
        ][..],
    ] {
        let heard = Heard::default();
        let sent = heard.send(chat_path(), caller_in(set), Ok(())).unwrap();
        assert_eq!(sent, NotesTo::Agent);
        let (chat, text) = heard.chat.take().unwrap();
        assert_eq!(chat, PathBuf::from("/state/herdr/acp/chat.sock"));
        assert_eq!(text, "Picked: B\n");
        assert!(heard.app.take().is_none(), "sent once, to the chat");
    }
}

#[test]
fn a_chat_that_did_not_take_them_leaves_them_to_the_app_for_its_pane() {
    let heard = Heard::default();
    let caller = caller_in(&[("HERDR_PANE_ID", "w1:p2")]);
    let refused = Err(pull_requests::Error::Rejected(Rejection::NotReady));
    assert_eq!(
        heard.send(chat_path(), caller, refused).unwrap(),
        NotesTo::Agent
    );
    assert!(heard.chat.take().is_some());
    assert_eq!(heard.app.take().unwrap().pane_id.as_deref(), Some("w1:p2"));
}

#[test]
fn a_chat_that_may_have_taken_them_is_not_sent_them_again() {
    let heard = Heard::default();
    let caller = caller_in(&[("HERDR_PANE_ID", "w1:p2")]);
    let error = heard
        .send(chat_path(), caller, Err(pull_requests::Error::Timeout))
        .unwrap_err();
    assert!(matches!(
        error,
        crate::Error::ChatPullRequests(pull_requests::Error::Timeout)
    ));
    assert!(heard.app.take().is_none());
}

#[test]
fn an_unreachable_chat_with_nowhere_else_says_why() {
    let heard = Heard::default();
    let missing = Err(pull_requests::Error::Connect(
        std::io::ErrorKind::NotFound.into(),
    ));
    let error = heard
        .send(chat_path(), caller_in(&[("HERDR_PANE_ID", "")]), missing)
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "the chat is not running or cannot be reached"
    );
    assert!(heard.chat.take().is_some());
    let invalid = Some(Err(pull_requests::Error::InvalidEndpoint));
    let error = heard.send(invalid, Caller::default(), Ok(())).unwrap_err();
    assert!(
        error.to_string().contains("does not name a chat"),
        "{error}"
    );
    assert!(heard.chat.take().is_none() && heard.app.take().is_none());
}

#[test]
fn no_agent_at_all_is_a_definite_rejection() {
    let heard = Heard::default();
    let error = heard.send(None, Caller::default(), Ok(())).unwrap_err();
    let crate::Error::Control(crate::control::Error::Rejected { code, message }) = &error else {
        panic!("a rejection, got {error:?}");
    };
    assert_eq!(*code, ErrorCode::InvalidRequest);
    assert_eq!(message, NO_AGENT);
}
