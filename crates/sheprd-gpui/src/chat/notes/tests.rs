#![allow(clippy::unwrap_used)]

use super::*;
use crate::chat::pull_requests::tests::{chat as fake_chat, private_address};
use sheprd_chat_protocol::Transcript;
use std::ffi::OsString;

#[test]
fn only_a_set_variable_names_a_chat() {
    assert!(chat(None).is_none());
    // sheprd-acp blanks inherited variables it does not pass on.
    assert!(chat(Some(&OsString::new())).is_none());
    assert!(matches!(
        chat(Some(&OsString::from("not-an-id"))),
        Some(Err(Error::InvalidEndpoint))
    ));
    let named = chat(Some(&OsString::from("ab".repeat(16))))
        .unwrap()
        .unwrap();
    assert!(named.to_string_lossy().contains(&"ab".repeat(16)));
}

#[test]
fn notes_go_to_the_chat_as_the_persons_next_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let address = private_address(dir.path());
    let server = fake_chat(&address, Transcript::new("Claude"), None);
    prompt(&address, "Picked: B\n").unwrap();
    let heard = server.join().unwrap();
    let ClientMessage::Command {
        command:
            Command::Prompt {
                text,
                attachments,
                origin: Some(origin),
            },
        ..
    } = &heard[1]
    else {
        panic!("a prompt, got {:?}", heard[1]);
    };
    assert_eq!(text, "Picked: B\n");
    assert!(attachments.is_empty());
    assert_eq!(*origin, Origin::new(Device::Desktop, Via::Local));
}

#[test]
fn a_refused_or_unreachable_chat_certainly_did_not_take_them() {
    let dir = tempfile::tempdir().unwrap();
    let address = private_address(dir.path());
    let refused = fake_chat(
        &address,
        Transcript::new("Claude"),
        Some(Rejection::NotReady),
    );
    let error = prompt(&address, "Picked: B\n").unwrap_err();
    assert!(matches!(error, Error::Rejected(Rejection::NotReady)));
    assert!(error.undelivered());
    refused.join().unwrap();

    let missing = private_address(tempfile::tempdir().unwrap().path());
    let error = prompt(&missing, "Picked: B\n").unwrap_err();
    assert!(matches!(error, Error::Connect(_)), "{error:?}");
    assert!(error.undelivered());
    // Too long for any chat: refused before connecting.
    let long = "x".repeat(MAX_PROMPT_SIZE + 1);
    assert!(prompt(&missing, &long).unwrap_err().undelivered());
    // Lost on the way: it may have arrived.
    assert!(!Error::Timeout.undelivered());
    assert!(!Error::Closed.undelivered());
}
