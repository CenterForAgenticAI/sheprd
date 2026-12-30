//! Which space closed, and chats that moved instead of closing.

use super::*;
use crate::session::briefs::HeldCreator;
use crate::session::tests::kept::kept;
use sheprd_chat_protocol::{
    continuation::{self, Fence},
    thread::ThreadId,
};

fn space_left(harness: &mut Harness, folder: &Path, space: Option<&str>, open: &[&Path]) {
    let command = Command::SpaceLeft {
        folder: folder.to_owned(),
        open: open.iter().map(|open| (*open).to_owned()).collect(),
        space: space.map(str::to_owned),
    };
    harness.command(9, command);
}

#[test]
fn a_space_is_known_by_its_id_when_its_shell_went_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    space_left(&mut harness, Path::new("/tmp"), Some("w4"), &[]);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).is_empty(), "another space");
    space_left(&mut harness, Path::new("/tmp"), Some("w3"), &[]);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).join("").contains("had its space closed"));
}

#[test]
fn a_worktree_with_another_space_open_is_told_only_once_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    let inside = path.join("crates");
    space_left(&mut harness, &path, None, &[Path::new("/w"), &inside]);
    poll(&mut harness, Duration::from_secs(7));
    poll(&mut harness, Duration::from_secs(14));
    assert!(woken(&harness).is_empty(), "one space of two");

    space_left(&mut harness, &path, None, &[&inside]);
    std::fs::remove_dir_all(&path).unwrap();
    poll(&mut harness, Duration::from_secs(7));
    poll(&mut harness, Duration::from_secs(14));
    assert!(woken(&harness).join("").contains("was deleted"));
}

#[test]
fn a_worktree_made_again_at_its_path_is_watched_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    std::fs::remove_dir_all(&path).unwrap();
    // Looked at while it is gone, then made again before that is told.
    poll(&mut harness, LATER);
    worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    poll(&mut harness, LATER * 2);
    assert!(woken(&harness).is_empty());
    assert_eq!(harness.session.briefs.children.worktrees().len(), 1);
}

#[test]
fn a_chat_that_moved_to_another_computer_was_not_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let mut chat = chat(dir.path());
    let _first = hold(&mut harness, 5, &chat);
    chat.moved = true;
    let second = hold(&mut harness, 6, &chat);
    let answered =
        |message: &ServerMessage| matches!(message, ServerMessage::Ack { rejected: None, .. });
    assert!(drain(&second).iter().any(answered), "it may close now");
    harness.input(Input::Detach(ConnId(5)));
    harness.input(Input::Detach(ConnId(6)));
    poll(&mut harness, LATER);
    let told = woken(&harness);
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("It goes on there"), "{}", told[0]);
    assert!(!told[0].contains("was closed"));
    assert_eq!(
        Automatic::headline(&told[0]).unwrap(),
        "\u{201c}Fix the relay\u{201d} was moved to another computer"
    );
}

#[test]
fn a_chat_says_that_it_moved_until_it_is_written_to_again() {
    let mut harness = ready();
    let creator = HeldCreator {
        endpoint: EndpointId::random(),
        finished: false,
        task: None,
    };
    harness.session.briefs.own = Some(EndpointId::random());
    harness.session.hold_again(creator);
    let moved = |harness: &Harness| {
        let link = harness.session.briefs.link.as_ref().unwrap();
        link.next().1.moved
    };
    assert!(!moved(&harness));
    harness.command(1, Command::MovedAway);
    assert!(moved(&harness));
    prompt(&mut harness, 0, "go on here");
    assert!(!moved(&harness));
}

#[cfg(unix)]
#[test]
fn a_moved_chat_may_close_only_once_its_creator_answered() {
    use crate::session::briefs::{Link, hold};
    use sheprd_chat_protocol::{ClientMessage, read_frame, write_frame};
    use sheprd_client::private_endpoint::Listener;
    use std::{
        io::{BufReader, BufWriter, Write},
        sync::mpsc,
    };

    let dir = tempfile::tempdir().unwrap();
    let address = dir.path().join("creator.sock");
    let listener = Listener::bind(&address).unwrap();
    let link = Link::new(EndpointId::random(), chat(dir.path()));
    assert!(!link.moved(true));
    let (answer, may_answer) = mpsc::channel::<()>();
    let creator = std::thread::spawn(move || {
        let (reader, writer, _closer) = listener.accept().unwrap().split().unwrap();
        let (mut reader, mut writer) = (BufReader::new(reader), BufWriter::new(writer));
        let _hello: ClientMessage = read_frame(&mut reader).unwrap().unwrap();
        let Some(ClientMessage::Command { id, .. }) = read_frame(&mut reader).unwrap() else {
            panic!("a hold");
        };
        may_answer.recv().unwrap();
        let ack = ServerMessage::Ack { id, rejected: None };
        write_frame(&mut writer, &ack).unwrap();
        writer.flush().unwrap();
    });
    let (_, told) = link.next();
    let holding = link.clone();
    let connected = move |_| {
        assert!(!holding.moved(true), "connected is not heard");
        answer.send(()).unwrap();
    };
    hold(&address, &told, connected, || link.told()).unwrap();
    creator.join().unwrap();
    assert!(link.moved(true));
    assert!(!link.moved(false));
}

#[test]
fn a_worker_that_connects_again_while_its_creator_moves_was_not_closed() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    let turn = prompt(&mut harness, 1, "first");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    let chat = chat(dir.path());
    let _first = hold(&mut harness, 5, &chat);
    let last = harness.transcript().last_entry_id().unwrap();
    let job = Uuid::new_v4();
    continuation::store(dir.path(), id, Some(&Fence::Preparing { job, last })).unwrap();
    let sync = |locked| Command::SyncHandoff { thread: id, locked };
    harness.command(1, sync(true));
    assert!(harness.transcript().read_only);
    harness.input(Input::Detach(ConnId(5)));
    let _second = hold(&mut harness, 6, &chat);
    continuation::store(dir.path(), id, None).unwrap();
    harness.command(1, sync(false));
    poll(&mut harness, LATER);
    assert!(woken(&harness).is_empty());
}

#[test]
fn another_spaces_shell_in_the_worktree_does_not_own_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    space_left(&mut harness, &path, Some("w4"), &[Path::new("/tmp")]);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).is_empty());
}

#[test]
fn closing_the_last_shared_space_after_the_original_is_news() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    space_left(&mut harness, Path::new("/tmp"), Some("w3"), &[&path]);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).is_empty());
    space_left(&mut harness, &path, Some("w4"), &[]);
    poll(&mut harness, Duration::from_secs(7));
    assert_eq!(woken(&harness).len(), 1);
}

#[test]
fn recreating_before_delivery_cancels_the_old_close_and_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    left(&mut harness, &path);
    std::fs::remove_dir_all(&path).unwrap();
    worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).is_empty());
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    assert_eq!(woken(&harness).len(), 1);
}
