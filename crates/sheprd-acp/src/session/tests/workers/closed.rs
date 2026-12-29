//! Hearing that a started chat was closed, or a made worktree deleted.

use std::path::{Path, PathBuf};

use super::*;

mod own;
mod spaces;
use sheprd_chat_protocol::{Automatic, StartedChat, StartedWorktree};

fn chat(folder: &Path) -> StartedChat {
    StartedChat {
        endpoint: EndpointId::random(),
        finished: false,
        folder: folder.to_owned(),
        moved: false,
        pane: Some("p_7".to_owned()),
        task: Some("Fix the relay".to_owned()),
    }
}

/// `chat` connects as client `conn` and holds on.
fn hold(harness: &mut Harness, conn: u64, chat: &StartedChat) -> Receiver<ServerMessage> {
    let held = harness.subscribe(conn, false, None);
    harness.command(
        conn,
        Command::HoldStartedChat {
            chat: Box::new(chat.clone()),
        },
    );
    held
}

fn poll(harness: &mut Harness, after: Duration) {
    harness.session.tick(Instant::now() + after);
}

fn worktree(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join(".git"), "gitdir: elsewhere").unwrap();
    path
}

fn watch(harness: &mut Harness, path: &Path) {
    let worktree = StartedWorktree {
        branch: Some("fix/relay".to_owned()),
        path: path.to_owned(),
        space: Some("w3".to_owned()),
    };
    harness.session.watch_worktree(worktree).unwrap();
}

/// The updates the chat was woken with.
fn woken(harness: &Harness) -> Vec<String> {
    let shown = harness.transcript().entries.iter().filter_map(|entry| {
        let EntryKind::User { text, .. } = &entry.kind else {
            return None;
        };
        Some(text.clone())
    });
    let queued = harness.transcript().queued.iter().map(|q| q.text.clone());
    shown
        .chain(queued)
        .filter(|text| Automatic::of(text) == Some(Automatic::Workers))
        .collect()
}

#[test]
fn a_closed_chat_wakes_the_one_that_started_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let held = hold(&mut harness, 5, &chat(dir.path()));
    drain(&held);
    harness.agent_says("hello");
    assert!(drain(&held).is_empty(), "nothing streams to it");
    assert_eq!(harness.session.remote_clients(), 0);
    poll(&mut harness, LATER);
    assert!(woken(&harness).is_empty(), "it still runs");

    harness.input(Input::Detach(ConnId(5)));
    assert!(harness.session.next_tick().is_some());
    poll(&mut harness, Duration::ZERO);
    assert!(woken(&harness).is_empty(), "it may come back");
    poll(&mut harness, LATER);
    let told = woken(&harness);
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("\"Fix the relay\" (pane p_7) was closed."));
    assert!(told[0].contains("had not reported its task finished"));
    assert_eq!(
        Automatic::headline(&told[0]).unwrap(),
        "\u{201c}Fix the relay\u{201d} was closed"
    );
    poll(&mut harness, MUCH_LATER);
    assert_eq!(woken(&harness).len(), 1, "told once");
}

#[test]
fn a_chat_that_connects_again_was_not_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let chat = chat(dir.path());
    let _first = hold(&mut harness, 5, &chat);
    harness.input(Input::Detach(ConnId(5)));
    let _second = hold(&mut harness, 6, &chat);
    poll(&mut harness, LATER);
    assert!(woken(&harness).is_empty());
}

#[test]
fn a_closed_chat_that_had_finished_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let _held = hold(&mut harness, 5, &chat(dir.path()));
    assert_eq!(hear(&mut harness, report("Fix the relay", "Done.")), None);
    harness.input(Input::Detach(ConnId(5)));
    poll(&mut harness, LATER);
    let told = woken(&harness).join("\n");
    assert!(
        told.contains("It had reported its task finished."),
        "{told}"
    );
}

#[test]
fn a_deleted_worktree_and_its_chat_make_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    let _held = hold(&mut harness, 5, &chat(&path));
    std::fs::remove_dir_all(&path).unwrap();
    poll(&mut harness, LATER);
    harness.input(Input::Detach(ConnId(5)));
    poll(&mut harness, LATER);
    let told = woken(&harness);
    assert_eq!(told.len(), 1);
    assert_eq!(
        Automatic::headline(&told[0]).unwrap(),
        "\u{201c}Fix the relay\u{201d} was closed and its folder deleted"
    );
}

#[test]
fn a_deleted_worktree_without_a_chat_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    poll(&mut harness, LATER);
    poll(&mut harness, MUCH_LATER);
    assert!(woken(&harness).is_empty(), "it stands");
    std::fs::remove_dir_all(&path).unwrap();
    poll(&mut harness, MUCH_LATER + LATER);
    poll(&mut harness, MUCH_LATER + LATER * 2);
    let told = woken(&harness);
    assert_eq!(told.len(), 1);
    assert_eq!(
        Automatic::headline(&told[0]).unwrap(),
        "Worktree \u{201c}fix/relay\u{201d} was deleted"
    );
}

/// What Sheprd sends as it closes the space in `folder` or deletes it.
fn left(harness: &mut Harness, folder: &Path) {
    harness.command(
        9,
        Command::SpaceLeft {
            folder: folder.to_owned(),
            open: Vec::new(),
            space: None,
        },
    );
}

#[test]
fn a_worktree_sheprd_deletes_is_told_without_waiting_for_a_look() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    // Said before the folder is gone, by two apps.
    left(&mut harness, &path);
    left(&mut harness, &path);
    std::fs::remove_dir_all(&path).unwrap();
    poll(&mut harness, Duration::from_secs(7));
    let told = woken(&harness);
    assert_eq!(told.len(), 1);
    assert_eq!(
        Automatic::headline(&told[0]).unwrap(),
        "Worktree \u{201c}fix/relay\u{201d} was deleted"
    );
}

#[test]
fn a_closed_space_whose_folder_stays_is_told_once_and_its_deletion_after() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    left(&mut harness, dir.path());
    left(&mut harness, Path::new("/elsewhere"));
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).is_empty(), "not a worktree it made");

    left(&mut harness, &path.join("crates"));
    poll(&mut harness, Duration::from_secs(7));
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    let told = woken(&harness).join("\n");
    assert_eq!(told.matches("had its space closed").count(), 1, "{told}");
    assert_eq!(
        Automatic::headline(&told).unwrap(),
        "Worktree \u{201c}fix/relay\u{201d} had its space closed"
    );

    std::fs::remove_dir_all(&path).unwrap();
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).join("\n").contains("was deleted"));
}

#[test]
fn a_chat_that_finished_before_its_creator_restarted_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let mut chat = chat(dir.path());
    chat.finished = true;
    let _held = hold(&mut harness, 5, &chat);
    harness.input(Input::Detach(ConnId(5)));
    poll(&mut harness, LATER);
    let told = woken(&harness).join("\n");
    assert!(
        told.contains("It had reported its task finished."),
        "{told}"
    );
}

#[test]
fn a_worktree_the_agent_removed_itself_is_no_news() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    prompt(&mut harness, 0, "clean up");
    std::fs::remove_dir_all(&path).unwrap();
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "git",
        "kind": "execute", "status": "completed",
        "rawInput": {"command": format!("git worktree remove {}", path.display())},
    }));
    poll(&mut harness, LATER);
    poll(&mut harness, LATER * 2);
    assert!(woken(&harness).is_empty());
}

#[test]
fn a_removal_that_failed_or_named_another_folder_hides_nothing() {
    for (status, folder) in [("failed", "fix-relay"), ("completed", "fix-relay-2")] {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = ready();
        let path = worktree(dir.path(), "fix-relay");
        watch(&mut harness, &path);
        prompt(&mut harness, 0, "clean up");
        let named = dir.path().join(folder);
        harness.update(json!({
            "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "git",
            "kind": "execute", "status": status,
            "rawInput": {"command": format!("git worktree remove '{}'", named.display())},
        }));
        std::fs::remove_dir_all(&path).unwrap();
        left(&mut harness, &path);
        poll(&mut harness, Duration::from_secs(7));
        assert_eq!(woken(&harness).len(), 1, "{status} {folder}");
    }
}

#[test]
fn only_a_worktree_on_this_computer_is_watched() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let refused = harness.session.watch_worktree(StartedWorktree {
        branch: None,
        path: dir.path().join("elsewhere"),
        space: None,
    });
    assert_eq!(refused, Err(Rejection::Other));
}

#[test]
fn worktrees_are_kept_with_the_session_until_they_are_gone() {
    let dir = tempfile::tempdir().unwrap();
    let briefs = dir.path().join("briefs");
    let mut harness = ready();
    harness.session.keep_briefs(briefs.clone());
    let (stays, goes) = (worktree(dir.path(), "a"), worktree(dir.path(), "b"));
    watch(&mut harness, &stays);
    watch(&mut harness, &goes);
    std::fs::remove_dir_all(&goes).unwrap();

    let mut config = config();
    config.load = Some("s1".to_owned());
    let mut continued = harness_with(config);
    continued.session.keep_briefs(briefs);
    let kept = continued.session.briefs.children.worktrees();
    assert_eq!(kept.len(), 1, "removed while it was away");
    assert_eq!(kept[0].path, stays);
}

#[cfg(unix)]
#[test]
fn a_hold_lasts_until_the_connection_ends_and_an_old_program_ends_it_for_good() {
    use crate::session::briefs::{Held, hold};
    use sheprd_chat_protocol::{ClientMessage, read_frame, write_frame};
    use sheprd_client::private_endpoint::Listener;
    use std::io::{BufReader, BufWriter, Write};

    let dir = tempfile::tempdir().unwrap();
    for (rejected, ended) in [
        (None, Held::Lost),
        (Some(Rejection::Unsupported), Held::Unsupported),
        (Some(Rejection::NotReady), Held::Refused),
    ] {
        let address = dir.path().join(format!("{ended:?}.sock"));
        let listener = Listener::bind(&address).unwrap();
        let expected = chat(dir.path());
        let sent = expected.clone();
        let creator = std::thread::spawn(move || {
            let (reader, writer, _closer) = listener.accept().unwrap().split().unwrap();
            let (mut reader, mut writer) = (BufReader::new(reader), BufWriter::new(writer));
            let hello: ClientMessage = read_frame(&mut reader).unwrap().unwrap();
            assert!(matches!(hello, ClientMessage::Hello { reports: false, .. }));
            let Some(ClientMessage::Command {
                command: Command::HoldStartedChat { chat },
                id,
            }) = read_frame(&mut reader).unwrap()
            else {
                panic!("a hold");
            };
            assert_eq!(*chat, expected);
            if rejected.is_some() {
                write_frame(&mut writer, &ServerMessage::Ack { id, rejected }).unwrap();
                writer.flush().unwrap();
            }
        });
        assert_eq!(
            hold(&address, &sent, drop, || panic!("it did not move")).unwrap(),
            ended
        );
        creator.join().unwrap();
    }
}

#[test]
fn a_chat_too_many_is_refused_and_a_known_one_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let first = chat(dir.path());
    let mut held = vec![hold(&mut harness, 100, &first)];
    held.extend((101..164).map(|conn| hold(&mut harness, conn, &chat(dir.path()))));
    let refused = |outbox: &Receiver<ServerMessage>| {
        drain(outbox).iter().any(|message| {
            matches!(
                message,
                ServerMessage::Ack {
                    rejected: Some(Rejection::NotReady),
                    ..
                }
            )
        })
    };
    assert!(!held.iter().any(refused));
    assert!(refused(&hold(&mut harness, 164, &chat(dir.path()))));
    assert!(!refused(&hold(&mut harness, 165, &first)));
}

#[test]
fn a_wait_for_the_creator_ends_when_it_writes() {
    use crate::session::briefs::Link;
    let link = Link::new(EndpointId::random(), chat(Path::new("/w")));
    assert!(!link.wait(Duration::from_millis(1)));
    let writer = link.clone();
    let wrote = std::thread::spawn(move || writer.address(EndpointId::random()));
    assert!(link.wait(Duration::from_secs(30)));
    wrote.join().unwrap();
}

#[test]
fn long_names_do_not_cost_the_kept_file() {
    let dir = tempfile::tempdir().unwrap();
    let briefs = dir.path().join("briefs");
    let mut harness = ready();
    harness.session.keep_briefs(briefs.clone());
    for at in 0..32 {
        let path = worktree(dir.path(), &format!("tree-{at}"));
        let branch = Some("\"".repeat(if at == 0 { 100_000 } else { 512 }));
        harness
            .session
            .watch_worktree(StartedWorktree {
                branch,
                path,
                space: None,
            })
            .unwrap();
    }
    let mut config = config();
    config.load = Some("s1".to_owned());
    let mut continued = harness_with(config);
    continued.session.keep_briefs(briefs);
    let kept = continued.session.briefs.children.worktrees();
    assert_eq!(kept.len(), 32);
    assert_eq!(kept[0].branch, None);
}

#[test]
fn a_space_opened_and_closed_again_is_told_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    let told = |harness: &Harness| {
        let words = woken(harness).join("\n");
        words.matches("had its space closed").count()
    };
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    // Another app, soon after.
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(20));
    assert_eq!(told(&harness), 1);
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(70));
    assert_eq!(told(&harness), 2);
}

#[test]
fn a_finished_chat_given_more_to_do_is_unfinished_when_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let mut chat = chat(dir.path());
    let _first = hold(&mut harness, 5, &chat);
    assert_eq!(hear(&mut harness, report("Fix the relay", "Done.")), None);
    // It connects again before the old connection is seen to end.
    chat.finished = false;
    let _second = hold(&mut harness, 6, &chat);
    harness.input(Input::Detach(ConnId(5)));
    poll(&mut harness, LATER);
    let closed = |harness: &Harness| woken(harness).join("\n");
    assert!(!closed(&harness).contains("was closed"));
    harness.input(Input::Detach(ConnId(6)));
    poll(&mut harness, LATER);
    let told = closed(&harness);
    assert!(
        told.contains("had not reported its task finished"),
        "{told}"
    );
}

#[cfg(unix)]
#[test]
fn news_for_the_creator_ends_the_connection_to_tell_it() {
    use crate::session::briefs::Link;
    use sheprd_client::private_endpoint::{Connection, Listener};
    use std::io::Read;

    let dir = tempfile::tempdir().unwrap();
    let address = dir.path().join("creator.sock");
    let listener = Listener::bind(&address).unwrap();
    let creator = EndpointId::random();
    let link = Link::new(creator.clone(), chat(dir.path()));
    let connect = || {
        let ours = Connection::connect(&address, Duration::from_secs(5)).unwrap();
        let theirs = listener.accept().unwrap();
        let (_, _, closer) = ours.split().unwrap();
        link.connected(closer);
        theirs.split().unwrap().0
    };
    let ended = |mut reader: Box<dyn Read>| assert_eq!(reader.read(&mut [0]).unwrap(), 0);

    assert!(!link.next().1.finished);
    let held = connect();
    link.finished();
    ended(Box::new(held));
    assert!(link.wait(Duration::ZERO), "connects again at once");
    assert!(link.next().1.finished);
    let held = connect();
    link.address(creator);
    ended(Box::new(held));
    // What changed while it connected ends that one too.
    ended(Box::new(connect()));
    assert!(!link.next().1.finished);
}
