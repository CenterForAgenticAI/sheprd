use super::*;
use sheprd_library::{Author, Filter, Host, Item, Kind, Library};
use std::{path::Path, time::Duration};

fn recorded(harness: &mut Harness, dir: &Path) -> PathBuf {
    let path = dir.join("library").join("library.sqlite3");
    let host = || {
        Some(Host {
            id: "host".into(),
            label: "studio".into(),
        })
    };
    harness.session.config.cwd = dir.to_owned();
    harness
        .session
        .keep_library(crate::library::Recorder::start_at(path.clone(), None, host).unwrap());
    path
}

/// The library's items once it holds `count`, as its own thread writes them.
fn wait_for(path: &Path, count: usize) -> Vec<Item> {
    let mut items = Vec::new();
    for _ in 0..500 {
        if path.exists()
            && let Ok(Some(library)) = Library::open_read_only(path)
        {
            items = library.list(&Filter::default(), 50).unwrap_or_default();
            if items.len() >= count {
                return items;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{count} items never came: {items:?}");
}

#[test]
fn a_whole_message_its_pictures_and_the_persons_files_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("chart.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(dir.path().join("sales.csv"), b"a,b\0").unwrap();
    let mut harness = ready();
    let path = recorded(&mut harness, dir.path());
    let attachment = serde_json::from_value(json!({"path": dir.path().join("sales.csv")})).unwrap();
    harness.command(
        0,
        Command::Prompt {
            origin: None,
            text: "Chart these sales".into(),
            attachments: vec![attachment],
        },
    );
    let id = harness.last_request("session/prompt")["id"]
        .as_i64()
        .unwrap();
    harness.agent_says("See https://example.com/da");
    harness.agent_says("ta and ![Sales by month](chart.png \"Q3 dips\")");
    harness.respond(id, json!({"stopReason": "end_turn"}));

    let items = wait_for(&path, 3);
    assert_eq!(items.len(), 3);
    let of = |kind| items.iter().find(|item| item.kind == kind).unwrap();
    // One address, though it streamed in two halves.
    assert_eq!(
        of(Kind::Link).url.as_deref(),
        Some("https://example.com/data")
    );
    let picture = of(Kind::Media);
    assert_eq!(picture.title.as_deref(), Some("Sales by month"));
    assert_eq!(picture.detail.as_deref(), Some("Q3 dips"));
    let file = of(Kind::File);
    assert_eq!(file.author, Author::User);
    assert_eq!(file.name.as_deref(), Some("sales.csv"));
    for item in &items {
        assert_eq!(item.source.chat, "Chart these sales");
        assert_eq!(item.source.agent, "claude");
        assert_eq!(item.source.pane.as_deref(), Some("p_1"));
        assert_eq!(item.source.session, "s1");
        assert_eq!(item.host.label, "studio");
    }
}

#[test]
fn a_message_is_not_recorded_while_it_streams_or_when_it_is_the_persons() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = recorded(&mut harness, dir.path());
    let id = prompt(&mut harness, 0, "Read https://example.com/mine");
    harness.agent_says("First https://example.com/first");
    harness.update(json!({"sessionUpdate": "tool_call", "toolCallId": "t",
        "title": "curl https://example.com/tool", "kind": "execute", "status": "pending"}));
    let items = wait_for(&path, 1);
    assert_eq!(items[0].label(), "https://example.com/first");
    harness.agent_says("Last https://user:pw@example.com/ https://example.com/last");
    harness.respond(id, json!({"stopReason": "end_turn"}));
    let items = wait_for(&path, 2);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].label(), "https://example.com/last");
}

#[test]
fn what_a_chat_sent_last_is_written_before_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = ready();
    let path = recorded(&mut harness, dir.path());
    let _id = prompt(&mut harness, 0, "Go");
    // The program is stopped while the agent still writes.
    harness.agent_says("Up at https://example.com/last");
    let recorder = harness.session.finish_library().unwrap();
    recorder.finish(Duration::from_secs(20));
    let library = Library::open_read_only(&path).unwrap().unwrap();
    let items = library.list(&Filter::default(), 5).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label(), "https://example.com/last");
}
