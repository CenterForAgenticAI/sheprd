#![allow(clippy::unwrap_used)]

use super::*;
use crate::chat::pull_requests::Error;

#[test]
fn a_caller_outside_a_chat_is_told_so_before_anything_is_sent() {
    let sent = send(None, "w1:p2", "Go on".into());
    assert!(matches!(sent, Err(Error::NoChat)), "{sent:?}");
    let sent = send(Some(OsStr::new("not a chat")), "w1:p2", "Go on".into());
    assert!(matches!(sent, Err(Error::InvalidEndpoint)), "{sent:?}");
}
