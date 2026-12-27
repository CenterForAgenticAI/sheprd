//! A longer file that takes over a session's name is read from its start.
use super::*;

#[test]
fn a_longer_file_of_the_same_age_is_not_an_append() {
    use std::os::windows::fs::FileTimesExt;
    let home = tempfile::tempdir().unwrap();
    let path = claude_file(home.path());
    let roots = roots(home.path());
    let mut store = Store::in_memory().unwrap();
    write(&path, fixtures::CLAUDE);
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    let created = fs::metadata(&path).unwrap().created().unwrap();

    let other = home.path().join("other");
    let text = "replacement ".repeat(fixtures::CLAUDE.len());
    let line = serde_json::json!({"type":"user","message":{"content":text}});
    write(&other, &format!("{line}\n"));
    fs::rename(&other, &path).unwrap();
    // NTFS does this by itself, unless the machine was slow.
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_times(fs::FileTimes::new().set_created(created))
        .unwrap();
    drop(file);

    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    let session = &store.sessions(None, 10).unwrap()[0];
    assert_eq!(session.messages, 1);
    let events = store.events(&session.id, 0, 10).unwrap();
    assert_eq!(events.len(), 1);
    assert!(events[0].text.starts_with("replacement"));
}
