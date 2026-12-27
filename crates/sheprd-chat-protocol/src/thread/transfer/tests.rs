use super::*;
use crate::{
    Entry, EntryKind,
    continuation::Fence,
    thread::{Thread, file},
};

fn message(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

/// An absolute folder on every system, as a record's must be.
fn folder(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(name)
}

fn keep(dir: &Path, id: ThreadId, entries: &[Entry]) {
    let mut thread = Thread::new(id, Agent::Claude);
    thread.opened("session-1");
    Record {
        created_ms: 1,
        cwd: folder("here"),
        thread,
        title: "Fix /here/work".into(),
        updated_ms: 2,
    }
    .write(dir)
    .unwrap();
    file::Writer::open(dir, &id)
        .unwrap()
        .append(&entries.iter().collect::<Vec<_>>())
        .unwrap();
}

fn packed(dir: &Path, id: ThreadId) -> Vec<u8> {
    let mut bytes = Vec::new();
    export(dir, id, &mut bytes).unwrap();
    bytes
}

#[test]
fn a_thread_arrives_whole_in_its_new_folder() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let id = ThreadId::random();
    let entries = [message(1, "one"), message(2, "two\nlines")];
    keep(from.path(), id, &entries);

    let bytes = packed(from.path(), id);
    import(to.path(), id, &folder("there"), bytes.as_slice()).unwrap();

    let record = Record::read(&record_path(to.path(), &id)).unwrap();
    assert_eq!(record.cwd, folder("there"));
    assert_eq!(
        record.thread.current().unwrap().session.as_deref(),
        Some("session-1")
    );
    let kept = file::Contents::read(&transcript_path(to.path(), &id)).unwrap();
    assert_eq!(kept.entries, entries);
}

#[test]
fn a_thread_coming_back_replaces_the_copy_left_here_and_keeps_its_transcript() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let id = ThreadId::random();
    keep(from.path(), id, &[message(1, "one"), message(2, "newer")]);
    keep(to.path(), id, &[message(1, "one")]);
    let path = transcript_path(to.path(), &id);
    let old = fs::read(&path).unwrap();

    import(
        to.path(),
        id,
        &folder("here"),
        packed(from.path(), id).as_slice(),
    )
    .unwrap();

    let entries = file::Contents::read(&path).unwrap().entries;
    assert_eq!(entries.len(), 2);
    assert_eq!(
        fs::read(path.with_extension(REPLACED_EXTENSION)).unwrap(),
        old
    );

    // Again, with more said since: the first copy stays as it was.
    let newer = fs::read(&path).unwrap();
    keep(from.path(), id, &[message(3, "newest")]);
    let bytes = packed(from.path(), id);
    for _ in 0..2 {
        import(to.path(), id, &folder("here"), bytes.as_slice()).unwrap();
    }
    assert_eq!(
        fs::read(path.with_extension(REPLACED_EXTENSION)).unwrap(),
        old
    );
    assert_eq!(fs::read(path.with_extension("replaced-2")).unwrap(), newer);
}

#[test]
fn a_thread_other_than_the_one_asked_for_changes_nothing() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (asked, sent) = (ThreadId::random(), ThreadId::random());
    keep(from.path(), sent, &[message(1, "theirs")]);
    keep(to.path(), sent, &[message(1, "ours")]);
    let path = transcript_path(to.path(), &sent);
    let ours = fs::read(&path).unwrap();

    let bytes = packed(from.path(), sent);
    assert!(matches!(
        import(to.path(), asked, &folder("there"), bytes.as_slice()),
        Err(Error::Other)
    ));
    assert_eq!(fs::read(&path).unwrap(), ours);
    assert!(!record_path(to.path(), &asked).exists());
}

#[test]
fn a_thread_a_chat_holds_or_another_move_fenced_is_left_alone() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let id = ThreadId::random();
    keep(from.path(), id, &[message(1, "one")]);
    let bytes = packed(from.path(), id);
    let cwd = &folder("there");

    let lock = Lock::acquire(to.path(), &id).unwrap();
    assert!(matches!(
        import(to.path(), id, cwd, bytes.as_slice()),
        Err(Error::Locked)
    ));
    drop(lock);
    assert!(!record_path(to.path(), &id).exists());

    let fence = Fence::Preparing {
        job: uuid::Uuid::new_v4(),
        last: EntryId(1),
    };
    for dir in [from.path(), to.path()] {
        continuation::store(dir, id, Some(&fence)).unwrap();
    }
    assert!(matches!(
        export(from.path(), id, Vec::new()),
        Err(Error::Moving)
    ));
    assert!(matches!(
        import(to.path(), id, cwd, bytes.as_slice()),
        Err(Error::Moving)
    ));
}

#[test]
fn a_chat_is_idle_only_with_nothing_left_to_lose() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut transcript = Transcript::default();
    let starting = Live::of(&transcript, dir.path());
    assert!(starting.idle);
    assert_eq!((starting.agent, starting.thread), (None, None));

    let mut thread = Thread::new(id, Agent::Codex);
    thread.opened("session-1");
    transcript.thread = Some(thread);
    transcript.status = crate::Status::Starting;
    // Nothing was sent to it yet, so it keeps no thread.
    let fresh = Live::of(&transcript, dir.path());
    assert!(fresh.idle);
    assert_eq!(fresh.thread, None);

    keep(dir.path(), id, &[message(1, "one")]);
    transcript.entries.push(message(1, "one"));
    assert!(!Live::of(&transcript, dir.path()).idle);
    transcript.status = crate::Status::Idle;
    let live = Live::of(&transcript, dir.path());
    assert!(live.idle);
    assert_eq!(live.last, Some(EntryId(1)));
    assert_eq!(live.session.as_deref(), Some("session-1"));
    assert_eq!(live.thread, Some(id));
}

#[test]
fn a_thread_grown_past_what_a_chat_reads_is_trimmed_on_arrival() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let id = ThreadId::random();
    let prompt = Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            files: 0,
            guest: None,
            note: None,
            text: "go".into(),
        },
    };
    keep(from.path(), id, &[prompt]);
    let mut bytes = packed(from.path(), id);
    let mut line = |entry: Entry| {
        bytes.extend(
            serde_json::to_vec(&serde_json::json!({"line": "entry", "entry": entry})).unwrap(),
        );
        bytes.push(b'\n');
    };
    // One line too long, then more of them than the file holds.
    line(message(2, &"x".repeat(file::MAX_LINE)));
    let text = "x".repeat(file::MAX_LINE - 1024);
    let last = 3 + MAX_FILE / text.len() as u64;
    for number in 3..=last {
        line(message(number, &text));
    }

    import(to.path(), id, &folder("there"), bytes.as_slice()).unwrap();
    let kept = file::Contents::read(&transcript_path(to.path(), &id)).unwrap();
    assert_eq!(kept.entries.first().unwrap().id, EntryId(1));
    assert_eq!(kept.entries.last().unwrap().id, EntryId(last));
    assert!(kept.is_trimmed(EntryId(2)) && kept.is_trimmed(EntryId(3)));
}
