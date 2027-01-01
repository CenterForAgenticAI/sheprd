//! A sleeping chat's conversation waits on disk, and is back before
//! anything reads it.

use std::time::{Duration, Instant};

use sheprd_chat_protocol::{
    Entry, ServerMessage,
    disk_watch::DiskNews,
    load_watch::{LoadNews, Metric},
};

use super::*;

fn later(seconds: u64) -> Instant {
    Instant::now() + Duration::from_secs(seconds)
}

/// A chat with a finished turn whose agent went to sleep, and its
/// conversation from before.
fn asleep(dir: &std::path::Path, id: ThreadId) -> (Harness, Transcript) {
    let mut chat = kept(dir, id, None);
    chat.session.configure_idle(30);
    chat.session.config.given = crate::mcp::Given::Launched { reads: true };
    let turn = prompt(&mut chat, 1, "first");
    chat.agent_says("answer");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    assert!(chat.session.idle_at(later(31 * 60), |_, _| true));
    let before = chat.transcript().clone();
    assert!(before.asleep && before.entries.len() >= 2);
    (chat, before)
}

/// [`asleep`], once its conversation left memory.
fn shelved(dir: &std::path::Path, id: ThreadId) -> (Harness, Transcript) {
    let (mut chat, before) = asleep(dir, id);
    let hour = later(60 * 60);
    assert!(chat.session.next_tick().is_some_and(|due| due <= hour));
    assert!(!chat.session.idle_at(hour, |_, _| panic!()));
    assert!(chat.session.shelf.holds());
    assert_eq!(chat.transcript().entries.capacity(), 0);
    (chat, before)
}

#[test]
fn a_client_gets_the_whole_conversation_and_it_leaves_memory_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    // Nothing is left to wait for.
    assert_eq!(chat.session.shelf.deadline(), None);
    let client = chat.subscribe(2, false, None);
    let messages = drain(&client);
    let ServerMessage::Snapshot { transcript, .. } = &messages[1] else {
        panic!("snapshot")
    };
    assert_eq!(transcript.entries, before.entries);
    // Shortly after, a client may still ask for more.
    assert!(!chat.session.idle_at(later(5), |_, _| panic!()));
    assert_eq!(chat.transcript().entries, before.entries);
    chat.session.idle_at(later(11), |_, _| panic!());
    assert!(chat.session.shelf.holds());
}

#[test]
fn a_wake_brings_the_conversation_back_and_it_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    chat.input(Input::Command {
        conn: ConnId(1),
        id: CommandId::random(),
        command: Command::Wake,
    });
    assert!(!chat.transcript().asleep);
    assert_eq!(chat.transcript().entries, before.entries);
    chat.session.shelve_at(later(60 * 60));
    assert_eq!(chat.transcript().entries, before.entries);
}

#[test]
fn a_change_to_the_conversation_brings_it_back_first() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    chat.session.notice(NoticeLevel::Info, "news".into());
    let entries = &chat.transcript().entries;
    assert_eq!(entries[..entries.len() - 1], before.entries);
    // It goes away again without another input.
    assert!(chat.session.shelf.deadline().is_some());
}

#[test]
fn ending_a_shelved_chat_saves_all_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let (mut chat, before) = shelved(dir.path(), id);
    chat.input(Input::Shutdown);
    assert_eq!(chat.transcript().entries, before.entries);
    drop(chat);
    let saved = contents(dir.path(), &id).entries;
    for text in ["first", "answer"] {
        assert!(
            saved.iter().any(|entry| match &entry.kind {
                EntryKind::User { text: said, .. } | EntryKind::Agent { text: said } =>
                    said == text,
                _ => false,
            }),
            "{text} is gone"
        );
    }
}

#[test]
fn a_conversation_that_cannot_be_written_stays_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = asleep(dir.path(), ThreadId::random());
    chat.session.keep.as_mut().unwrap().dir = dir.path().join("missing");
    chat.session.shelve_at(later(60 * 60));
    assert!(!chat.session.shelf.holds());
    assert_eq!(chat.transcript().entries, before.entries);
}

/// A chat no one used for five minutes, whose agent still runs.
fn idle(dir: &std::path::Path, id: ThreadId) -> (Harness, Transcript) {
    let mut chat = kept(dir, id, None);
    // Never sleeps, as with an agent that cannot resume.
    chat.session.configure_idle(0);
    let turn = prompt(&mut chat, 1, "first");
    chat.agent_says("answer");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    let before = chat.transcript().clone();
    chat.session.idle_at(later(60), |_, _| panic!());
    assert_eq!(chat.session.shelf.deadline(), None);
    chat.session.idle_at(later(6 * 60), |_, _| panic!());
    chat.session.idle_at(later(7 * 60), |_, _| panic!());
    assert!(chat.session.shelf.holds());
    assert!(!chat.transcript().asleep);
    (chat, before)
}

#[test]
fn an_idle_chat_whose_agent_runs_lets_its_conversation_go_too() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = idle(dir.path(), ThreadId::random());
    let turn = prompt(&mut chat, 1, "second");
    let entries = &chat.transcript().entries;
    assert_eq!(entries[..before.entries.len()], before.entries);
    // Work under way keeps it.
    chat.session.shelve_at(later(60 * 60));
    assert!(!chat.session.shelf.holds());
    chat.agent_says("more");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    assert!(chat.transcript().entries.len() > before.entries.len() + 1);
}

#[test]
fn an_agent_that_speaks_up_finds_the_conversation_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = idle(dir.path(), ThreadId::random());
    chat.agent_says("a late word");
    let entries = &chat.transcript().entries;
    assert_eq!(
        entries[..before.entries.len() - 1],
        before.entries[..before.entries.len() - 1]
    );
    assert!(!chat.session.shelf.holds());
}

#[test]
fn a_chat_whose_conversation_is_away_can_still_go_to_sleep() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = idle(dir.path(), ThreadId::random());
    chat.session.configure_idle(30);
    chat.session.config.given = crate::mcp::Given::Launched { reads: true };
    chat.session.idle_at(later(6 * 60), |_, _| panic!());
    chat.session.idle_at(later(7 * 60), |_, _| panic!());
    assert!(chat.session.shelf.holds());
    assert!(chat.session.idle_at(later(31 * 60), |_, _| true));
    assert!(chat.transcript().asleep);
    assert_eq!(chat.transcript().entries, before.entries);
}

#[test]
fn a_conversation_that_cannot_be_read_back_says_so_and_spares_what_was_saved() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let (mut chat, _) = idle(dir.path(), id);
    let saved = contents(dir.path(), &id).entries;
    chat.session.shelf.spoil();
    chat.session.unshelve();
    let transcript = chat.transcript();
    assert!(transcript.truncated);
    assert!(matches!(
        transcript.entries.as_slice(),
        [Entry {
            kind: EntryKind::Notice {
                level: NoticeLevel::Warning,
                ..
            },
            ..
        }]
    ));
    assert!(chat.session.checkpoint.is_none());
    let turn = prompt(&mut chat, 1, "second");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    let now = contents(dir.path(), &id).entries;
    for entry in saved {
        assert!(now.contains(&entry), "{entry:?} is gone");
    }
}

#[test]
fn what_was_said_while_idle_is_saved_before_the_conversation_goes() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let (mut chat, _) = asleep(dir.path(), id);
    chat.session.notice(NoticeLevel::Info, "said idle".into());
    chat.session.shelve_at(later(60 * 60));
    assert!(chat.session.shelf.holds());
    chat.session.shelf.spoil();
    chat.session.unshelve();
    assert!(
        contents(dir.path(), &id).entries.iter().any(
            |entry| matches!(&entry.kind, EntryKind::Notice { text, .. } if text == "said idle")
        )
    );
}

/// Attaching is no use of the chat, so no other timer lets these go.
#[test]
fn image_copies_made_for_a_client_go_with_the_conversation() {
    const PNG: &str = "iVBORw0KGgo=";
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, _) = asleep(dir.path(), ThreadId::random());
    let image = json!({
        "type": "image", "author": "agent",
        "image": {"mime_type": "image/png", "data": PNG},
    });
    let image = serde_json::from_value(image).unwrap();
    let push = chat.session.projector.component(image);
    chat.session.emit(push);
    chat.session.shelve_at(later(60 * 60));
    assert!(chat.session.shelf.holds());

    let caps = ClientCaps {
        initial_tail: 0,
        lazy_media: true,
        ..ClientCaps::default()
    };
    let client = chat.subscribe_with(2, false, None, caps);
    let media = chat
        .transcript()
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            EntryKind::Image { image, .. } => image.content_meta().map(|(id, _)| id),
            _ => None,
        })
        .unwrap();
    assert!(chat.session.media.get(&media).is_some());
    chat.session.idle_at(later(11), |_, _| panic!());
    assert!(chat.session.shelf.holds());
    assert!(chat.session.media.get(&media).is_none());

    // The client can still ask for it.
    drain(&client);
    chat.command(2, Command::LoadMedia { id: media });
    assert!(drain(&client).iter().any(|message| matches!(
        message,
        ServerMessage::Media { image: Some(image), .. } if image.data == PNG
    )));
}

/// One with a dev server, say: its sleep comes due again and again, sooner
/// still while an update waits.
#[test]
fn a_chat_that_cannot_sleep_leaves_its_conversation_away() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, _) = idle(dir.path(), ThreadId::random());
    chat.session.configure_idle(30);
    chat.session.config.given = crate::mcp::Given::Launched { reads: true };
    chat.session.update_waits(Instant::now());
    let mut asked = 0;
    for minutes in 6..60 {
        chat.session.idle_at(later(minutes * 60), |_, _| {
            asked += 1;
            false
        });
        assert!(chat.session.shelf.holds(), "after {minutes} minutes");
    }
    assert!(asked > 1);
    assert!(!chat.transcript().asleep);
}

#[cfg(unix)]
fn run(chat: &mut Harness, line: &str) {
    chat.session.config.cwd = std::env::temp_dir();
    chat.input(Input::Command {
        conn: ConnId(1),
        id: CommandId::random(),
        command: Command::RunCommand { line: line.into() },
    });
}

/// The conversation stays while a command the person ran writes to it, and
/// goes away again once the command ended.
#[cfg(unix)]
#[test]
fn a_command_run_in_a_sleeping_chat_keeps_the_conversation_until_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    run(&mut chat, "sleep 0.3; echo merged");
    assert!(chat.transcript().asleep, "it needs no agent");
    chat.session.shelve_at(later(60 * 60));
    assert!(!chat.session.shelf.holds());
    let limit = later(20);
    while chat.session.runs.any() {
        assert!(Instant::now() < limit, "the command never ended");
        std::thread::sleep(Duration::from_millis(20));
        chat.session.tick(Instant::now());
    }
    let entries = chat.transcript().entries.clone();
    assert_eq!(entries[..before.entries.len()], before.entries);
    let EntryKind::Tool(tool) = &entries.last().unwrap().kind else {
        panic!("the command")
    };
    assert_eq!(tool.status, sheprd_chat_protocol::ToolStatus::Completed);
    assert!(chat.session.next_tick().is_some_and(|due| due <= later(11)));
    chat.session.shelve_at(later(11));
    assert!(chat.session.shelf.holds());
}

#[cfg(unix)]
#[test]
fn an_agent_does_not_sleep_while_a_command_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = kept(dir.path(), ThreadId::random(), None);
    chat.session.configure_idle(30);
    chat.session.config.given = crate::mcp::Given::Launched { reads: true };
    let turn = prompt(&mut chat, 1, "first");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    run(&mut chat, "sleep 30");
    assert!(!chat.session.idle_at(later(31 * 60), |_, _| true));
    assert!(!chat.transcript().asleep);
}

#[test]
fn a_look_at_the_worktrees_leaves_it_away_and_a_deleted_one_brings_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = shelved(dir.path(), ThreadId::random());
    let tree = dir.path().join("fix-relay");
    std::fs::create_dir(&tree).unwrap();
    std::fs::write(tree.join(".git"), "gitdir: elsewhere").unwrap();
    let worktree = sheprd_chat_protocol::StartedWorktree {
        branch: None,
        path: tree.clone(),
        space: None,
    };
    chat.session.watch_worktree(worktree).unwrap();
    chat.session.tick(later(2 * 60));
    assert!(chat.session.shelf.holds(), "nothing to tell");
    std::fs::remove_dir_all(&tree).unwrap();
    chat.session.tick(later(4 * 60));
    chat.session.tick(later(5 * 60));
    assert!(!chat.session.shelf.holds());
    let entries = &chat.transcript().entries;
    assert_eq!(entries[..before.entries.len()], before.entries[..]);
    let told = |text: &String| text.contains("was deleted");
    let shown = entries.iter().filter_map(|entry| match &entry.kind {
        EntryKind::User { text, .. } => Some(text),
        _ => None,
    });
    let queued = chat.transcript().queued.iter().map(|queued| &queued.text);
    assert_eq!(shown.chain(queued).filter(|text| told(text)).count(), 1);
}

#[test]
fn news_the_chat_waited_for_brings_the_conversation_back() {
    let now = Instant::now();
    for metric in Metric::ALL {
        let dir = tempfile::tempdir().unwrap();
        let (mut chat, before) = idle(dir.path(), ThreadId::random());
        let news = LoadNews::Fell {
            metric,
            average: 12,
            seconds: 30,
            below: 40,
        };
        chat.session.watches.load(metric).hold(news, now);
        assert_told(&mut chat, &before);
    }
    let dir = tempfile::tempdir().unwrap();
    let (mut chat, before) = idle(dir.path(), ThreadId::random());
    let news = DiskNews::Freed {
        free: 62,
        wanted: 50,
    };
    chat.session.watches.disk.hold(news, now);
    assert_told(&mut chat, &before);
}

/// The news due wakes the agent of a chat whose conversation was away, and
/// comes after all of it.
fn assert_told(chat: &mut Harness, before: &Transcript) {
    assert!(chat.session.shelf.holds());
    chat.session.tick(Instant::now());
    assert!(!chat.session.shelf.holds());
    let entries = &chat.transcript().entries;
    assert_eq!(entries[..before.entries.len()], before.entries);
    assert!(entries.len() > before.entries.len(), "the agent was told");
}
