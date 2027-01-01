use super::*;
use sheprd_chat_protocol::{
    Entry, EntryKind,
    thread::{Record, Thread, file::Writer},
};

#[test]
fn prepare_leaves_the_live_thread_alone_and_writes_one_private_child() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let id = ThreadId::random();
    let record = Record {
        thread: Thread::new(id, Agent::Claude),
        cwd: dir.path().to_owned(),
        title: "Source".into(),
        created_ms: 1,
        updated_ms: 2,
    };
    record.write(dir.path())?;
    let mut writer = Writer::open(dir.path(), &id)?;
    let prompt = Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            text: "chosen text".into(),
            files: 0,
            guest: None,
            note: Some("hidden".into()),
        },
    };
    let reply = Entry {
        id: EntryId(2),
        kind: EntryKind::Agent {
            text: "later".into(),
        },
    };
    writer.append(&[&prompt, &reply])?;
    let parent = Parent {
        thread: id,
        through: prompt.id,
    };
    let prepared = prepare(dir.path().to_owned(), parent.clone())?;
    assert_ne!(prepared.id, id);
    let child = Launch::take(dir.path(), prepared.id)?;
    assert_eq!(child.parent, Some(parent));
    assert_eq!(child.agent, Agent::Claude);
    assert_eq!(child.cwd, record.cwd);
    assert!(child.fork.is_none());
    assert!(child.quote.contains("chosen text"));
    assert!(!child.quote.contains("later") && !child.quote.contains("hidden"));
    assert!(Launch::take(dir.path(), prepared.id).is_err());
    assert_eq!(
        writer.read_entries(&[prompt.id, reply.id])?,
        [prompt, reply]
    );
    Ok(())
}
