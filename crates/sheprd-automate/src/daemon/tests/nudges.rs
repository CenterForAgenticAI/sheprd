//! Nudges reach the file other programs look at, and this daemon's `on_pr`.
use crate::daemon::tests::{schedule::daemon, *};
use sheprd_chat_protocol::nudge::{Kind, LOOK_EVERY, Nudge, Reader, Target, dir_beside};

#[test]
fn a_nudge_reaches_the_programs_that_look_for_them() {
    let fixture = Fixture::new();
    let (mut daemon, _finished) = daemon(&fixture);
    let dir = dir_beside(fixture.paths.worktree_rail.as_ref().unwrap());
    let mut reader = Reader::new(&dir);
    let now = Instant::now();
    assert!(reader.poll(now).is_empty());
    daemon.send_nudges(1_000);
    assert!(!dir.exists(), "wrote with nothing to say");

    let nudge = Nudge::new("org/app", Kind::Greptile, Target::Pull(7)).unwrap();
    daemon.hooks.nudges.push([nudge.clone(), nudge.clone()]);
    let before = sheprd_chat_protocol::github_calls::now_ms();
    daemon.send_nudges(1_002);
    let got = reader.poll(now + LOOK_EVERY);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].nudge, nudge);
    assert!(got[0].seq >= before);
}
