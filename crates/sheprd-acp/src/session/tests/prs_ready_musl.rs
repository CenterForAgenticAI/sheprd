//! `sheprd chat rail prs-ready` in the static builds, which have no Luau to
//! draw its panel with.

use super::*;
use sheprd_chat_protocol::prs_ready::State;

#[test]
fn getting_pull_requests_ready_is_refused_and_starts_nothing() {
    let mut harness = ready();
    let urls = vec!["https://github.com/o/r/pull/3".to_owned()];
    let state = State::On;
    harness.command(1, Command::SetPrsReady { state, urls });
    let answer = harness.session.handled.back().unwrap().1;
    assert_eq!(answer, Some(Rejection::Unsupported));
    assert!(harness.transcript().rail_panels.is_empty());
    assert!(harness.session.prs_ready.is_none());
    assert!(harness.session.watches.listed().is_empty());
}
