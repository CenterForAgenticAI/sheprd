use super::*;
use sheprd_chat_protocol::{
    Agent, Entry,
    thread::{Thread, file::Writer},
};
use std::fs;

fn prompt(id: u64, text: &str, files: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files,
            guest: None,
            note: Some("hidden notes".into()),
        },
    }
}

#[test]
fn rewind_preview_requires_exact_arguments() {
    let id = ThreadId::random();
    let text = id.to_string();
    let parse = |args: &[&str]| crate::cli::parse(args.iter().map(OsString::from));
    assert_eq!(
        parse(&["rewind", &text, "42"]),
        Ok(Parsed::Rewind(Command {
            thread: id,
            prompt: EntryId(42),
            edit: false,
            files: false,
            apply: false,
        }))
    );
    assert!(parse(&["rewind", &text, "42", "--edit-prompt"]).is_ok());
    assert!(parse(&["rewind", &text, "42", "--edit-prompt", "--edit-prompt"]).is_err());
    assert!(parse(&["rewind", &text, "42", "--files", "--apply"]).is_ok());
    assert!(parse(&["rewind", &text, "42", "--yes"]).is_err());
    assert!(parse(&["rewind", &text, "-1"]).is_err());
    assert!(parse(&["rewind", "bad", "1"]).is_err());
}

#[test]
fn only_visible_earlier_messages_reach_a_fresh_launch() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let id = ThreadId::random();
    let record = Record {
        thread: Thread::new(id, Agent::Codex),
        created_ms: 1,
        updated_ms: 2,
        cwd: dir.into(),
        title: "sample".into(),
    };
    record.write(dir)?;
    let mut writer = Writer::open(dir, &id)?;
    writer.append(&[
        &prompt(1, "first\n📎 private.txt", 1),
        &Entry {
            id: EntryId(2),
            kind: EntryKind::Thought {
                text: "private thoughts".into(),
            },
        },
        &Entry {
            id: EntryId(3),
            kind: EntryKind::Agent {
                text: "reply".into(),
            },
        },
        &prompt(4, "excluded\n📎 private.txt", 1),
        &prompt(5, "later", 0),
    ])?;
    let original = fs::read(writer.path())?;
    let parent = |entry| {
        Some(Parent {
            thread: id,
            through: EntryId(entry),
        })
    };
    let mut command = Command {
        thread: id,
        prompt: EntryId(4),
        edit: true,
        files: false,
        apply: true,
    };
    let (lock, launch) = source(dir, dir, &command)?;
    assert!(source(dir, dir, &command).is_err());
    let live = edit(dir, dir, id, EntryId(4))?;
    assert_eq!(live.draft, launch.draft);
    assert_eq!(live.parent, launch.parent);
    assert!(live.quote.contains("| User: first\n| Agent: reply\n"));
    assert!(!live.quote.contains("excluded"));
    assert!(edit(dir, &dir.join("elsewhere"), id, EntryId(4)).is_err());
    assert!(launch.fork.is_none());
    let child = ThreadId::random();
    launch.write(dir, child)?;
    let start = Launch::take(dir, child)?;
    assert!(Launch::take(dir, child).is_err());
    assert_eq!(start.parent, parent(4));
    assert_eq!(start.draft.as_deref(), Some("excluded"));
    assert!(start.quote.contains("first") && start.quote.contains("reply"));
    for absent in ["private", "excluded", "later", "hidden notes"] {
        assert!(!start.quote.contains(absent));
    }
    let oversized = Contents {
        entries: vec![
            prompt(1, &"x".repeat(handoff::ENTRY_CAP), 0),
            prompt(4, "edit me", 0),
        ],
        trimmed: Vec::new(),
    };
    let edited = before(dir, &oversized, &record, &command)?;
    assert_eq!(edited.draft.as_deref(), Some("edit me"));
    assert!(edited.quote.contains("too long"));
    command.edit = false;
    assert!(before(dir, &oversized, &record, &command).is_err());
    drop(lock);
    assert_eq!(source(dir, dir, &command)?.1.parent, parent(3));
    command.prompt = EntryId(1);
    assert!(source(dir, dir, &command)?.1.parent.is_none());
    command.edit = true;
    let first = edit(dir, dir, id, command.prompt)?;
    assert_eq!(first.parent, parent(1));
    assert!(first.quote.is_empty());
    assert_eq!(first.draft.as_deref(), Some("first"));
    assert_eq!(source(dir, dir, &command)?.1.parent, first.parent);
    command.prompt = EntryId(3);
    assert!(source(dir, dir, &command).is_err());
    command.prompt = EntryId(1);
    assert_eq!(original, fs::read(writer.path())?);
    fs::write(dir.join(format!("{id}.turns")), b"corrupt")?;
    assert!(source(dir, dir, &command).is_err());
    Ok(())
}

#[test]
fn concurrent_kept_chat_blocks_file_rewind_only_in_its_checkout() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let checkout = dir.join("checkout");
    let id = ThreadId::random();
    let peer = ThreadId::random();
    Record {
        thread: Thread::new(peer, Agent::Claude),
        created_ms: 1,
        updated_ms: 2,
        cwd: checkout.join("nested"),
        title: "another writer".into(),
    }
    .write(dir)?;
    let live = thread::Lock::acquire(dir, &peer)?;
    assert!(other_threads(dir, &checkout, id).is_err());
    assert!(other_threads(dir, &dir.join("elsewhere"), id)?.is_empty());
    drop(live);
    let held = other_threads(dir, &checkout, id)?;
    assert!(thread::Lock::acquire(dir, &peer).is_err());
    drop(held);
    assert!(thread::Lock::acquire(dir, &peer).is_ok());
    Ok(())
}

#[test]
fn both_rewind_routes_exclude_saved_briefs_from_a_previous_provider() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = &temp.path().join("threads");
    let id = ThreadId::random();
    let mut thread = Thread::new(id, Agent::Codex);
    thread.opened("first");
    thread.switch(Agent::Claude, Some(EntryId(2)));
    thread.opened("second");
    let record = Record {
        thread,
        created_ms: 0,
        updated_ms: 1,
        cwd: dir.clone(),
        title: "test".into(),
    };
    record.write(dir)?;
    let mut writer = Writer::open(dir, &id)?;
    writer.append(&[&prompt(1, "worker brief", 0), &prompt(2, "mine", 0)])?;
    crate::briefs::save(
        &temp.path().join("briefs"),
        "first",
        crate::briefs::Known::of("worker brief", None),
    )?;
    let mut command = Command {
        thread: id,
        prompt: EntryId(1),
        edit: true,
        files: false,
        apply: false,
    };
    assert!(edit(dir, dir, id, command.prompt).is_err());
    assert!(source(dir, dir, &command).is_err());
    command.prompt = EntryId(2);
    let (_, selected) = source(dir, dir, &command)?;
    assert_eq!(selected.agent, Agent::Codex);
    assert_eq!(selected.draft.as_deref(), Some("mine"));
    Ok(())
}
