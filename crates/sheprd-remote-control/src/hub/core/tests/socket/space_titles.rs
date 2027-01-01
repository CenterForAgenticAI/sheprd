//! A new worktree's space takes the title its agent gives, from a chat
//! program's stream to the core's shared document, with no desktop there.

use super::shared_spaces::{document, fake_sharing, shared};
use super::*;
use crate::hub::{layout::Chat, space_title::Titles};
use sheprd_chat_protocol::{
    Agent, Change, ClientMessage, Cursor, ServerMessage, SpaceTitle, Transcript, read_frame,
    thread::{Thread, ThreadId},
    write_frame,
};
use sheprd_client::{private_endpoint::Listener, protocol::ClientShellWorktree};
use sheprd_session::{
    NamedBy,
    spaces::{Edit, Spaces},
};
use std::io::{BufReader, BufWriter, Write};

const ENDPOINT: &str = "0123456789abcdef0123456789abcdef";

/// The listed space `space-a`, a checkout running one chat.
fn listed(linked: bool) -> Layout {
    let mut layout = Layout {
        connected: true,
        ..Layout::default()
    };
    layout.workspaces.push(Workspace {
        id: "space-a".into(),
        label: "app".into(),
        branch: None,
        cwd: "/code/app".into(),
        worktree: Some(ClientShellWorktree {
            key: "/code/app/.git".into(),
            label: "app".into(),
            is_linked_worktree: linked,
        }),
        session: None,
        chats: vec![Chat {
            pane: "core:p1".into(),
            tab: "core:tab:tab-a".into(),
            endpoint: ENDPOINT.parse().unwrap(),
            agent: None,
            title: "Claude".into(),
            named: false,
            status: sheprd_client::protocol::AgentStatus::Working,
        }],
        terminals: Vec::new(),
    });
    layout
}

fn thread(title: &str, over: Option<&str>) -> Thread {
    let mut thread = Thread::new(ThreadId::random(), Agent::Claude);
    thread.space_title = Some(SpaceTitle {
        title: title.into(),
        over: over.map(str::to_owned),
    });
    thread
}

/// The name of `space-a` in the document, and who gave it.
fn name(spaces: &Spaces) -> (String, NamedBy) {
    let kept = spaces.workspace("space-a").unwrap();
    (kept.label.clone(), kept.named)
}

async fn becomes(fake: &Fake, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while name(&shared(fake)) != (label.to_owned(), NamedBy::Agent) {
        assert!(Instant::now() < deadline, "never called {label}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Deals with the title `title` once the hub has it from the chat.
async fn dealt_with(hub: &Arc<Hub>, title: &str) -> Titles {
    let deadline = Instant::now() + Duration::from_secs(10);
    let has = || Some(hub.chat("core:p1")?.space_title()?.title == title);
    while has() != Some(true) {
        assert!(Instant::now() < deadline, "never given {title}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mut titles = Titles::default();
    hub.name_spaces(&mut titles).await;
    titles
}

/// Runs a hub on `layout` whose chat program first says `first`, then each
/// title sent.
fn hub_with_chat(
    dir: &std::path::Path,
    source: &Arc<Source>,
    layout: Layout,
    first: Transcript,
) -> (Arc<Hub>, mpsc::Sender<Thread>) {
    let path = sheprd_chat_protocol::endpoint_path(dir, &ENDPOINT.parse().unwrap());
    let listener = Listener::bind(&path).unwrap();
    let (titles, given) = mpsc::channel::<Thread>();
    thread::spawn(move || {
        let (reader, writer, _closer) = listener.accept().unwrap().split().unwrap();
        let (mut reader, mut writer) = (BufReader::new(reader), BufWriter::new(writer));
        read_frame::<_, ClientMessage>(&mut reader).unwrap();
        let epoch = uuid::Uuid::new_v4();
        let mut send = |message: &ServerMessage| {
            write_frame(&mut writer, message).unwrap();
            writer.flush().unwrap();
        };
        send(&ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: None,
            version: sheprd_chat_protocol::VERSION,
        });
        send(&ServerMessage::Snapshot {
            cursor: Cursor { epoch, seq: 0 },
            transcript: Box::new(first),
        });
        for (seq, thread) in (1..).zip(given) {
            send(&ServerMessage::Change {
                cursor: Cursor { epoch, seq },
                change: Change::Thread { thread },
            });
        }
    });
    let mut hub = Hub::offline_in(layout.clone(), Some(dir.to_owned()), None);
    hub.core = Some(source.clone());
    let hub = Arc::new(hub);
    hub.reconcile(&layout);
    (hub, titles)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worktrees_space_takes_its_agents_titles_with_no_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let (source, fake) = fake_sharing(dir.path(), Some(document()), vec![record("t1")]);
    source.poll().unwrap();
    let (hub, titles) = hub_with_chat(dir.path(), &source, listed(true), Transcript::new("Claude"));
    let follower = tokio::spawn(hub.clone().follow_space_titles());

    titles.send(thread("Fix login", None)).unwrap();
    becomes(&fake, "Fix login").await;
    titles.send(thread("Ship it", Some("Fix login"))).unwrap();
    becomes(&fake, "Ship it").await;

    // The person's own name stays, also over a title asked to replace it.
    source
        .change_spaces(|spaces| {
            Ok(spaces.apply(Edit::RenameWorkspace {
                id: "space-a".into(),
                label: "Mine".into(),
                by: NamedBy::Person,
                over: None,
            })?)
        })
        .unwrap();
    titles.send(thread("Taken over", Some("Mine"))).unwrap();
    dealt_with(&hub, "Taken over").await;
    assert_eq!(name(&shared(&fake)), ("Mine".into(), NamedBy::Person));

    follower.abort();
    let _ = follower.await;
    drop((hub, source));
    fake.server.join().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_title_given_before_the_daemon_started_names_only_a_linked_worktree() {
    for linked in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (source, fake) = fake_sharing(dir.path(), Some(document()), vec![record("t1")]);
        source.poll().unwrap();
        let first = Transcript {
            thread: Some(thread("Fix login", None)),
            ..Transcript::new("Claude")
        };
        let (hub, _titles) = hub_with_chat(dir.path(), &source, listed(linked), first);
        let follower = tokio::spawn(hub.clone().follow_space_titles());
        if linked {
            becomes(&fake, "Fix login").await;
        } else {
            dealt_with(&hub, "Fix login").await;
            assert_eq!(name(&shared(&fake)), ("app".into(), NamedBy::Nobody));
        }
        follower.abort();
        let _ = follower.await;
        drop((hub, source));
        fake.server.join().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_herdr_1_space_is_left_and_not_retried_with_no_core_running() {
    let dir = tempfile::tempdir().unwrap();
    let (source, fake) = fake_sharing(dir.path(), None, Vec::new());
    lock(&source.state).core = None;
    let mut layout = listed(true);
    layout.workspaces[0].id = "w1".into();
    let first = Transcript {
        thread: Some(thread("Fix login", None)),
        ..Transcript::new("Claude")
    };
    let (hub, _titles) = hub_with_chat(dir.path(), &source, layout, first);
    assert!(dealt_with(&hub, "Fix login").await.retry_at.is_empty());
    drop((hub, source));
    fake.server.join().unwrap();
}
