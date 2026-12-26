//! A file that takes over a session's name is read from its start, and an
//! index from before file IDs were kept is not read again.
use super::*;
use rusqlite::Connection;

fn count(connection: &Connection, sql: &str) -> i64 {
    connection.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn has_ids(store: &Store) -> bool {
    count(
        &store.connection,
        "SELECT count(*) FROM sqlite_master WHERE name = 'file_ids'",
    ) != 0
}

#[test]
fn an_index_without_file_ids_reads_only_what_was_added() {
    let home = tempfile::tempdir().unwrap();
    let path = claude_file(home.path());
    let roots = roots(home.path());
    let mut store = Store::in_memory().unwrap();
    write(&path, fixtures::CLAUDE);
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    assert_eq!(has_ids(&store), cfg!(windows));
    // As an older version left it.
    store
        .connection
        .execute_batch("DROP TABLE IF EXISTS file_ids")
        .unwrap();
    let highest = "SELECT max(id) FROM events";
    let lowest = "SELECT min(id) FROM events";
    let (first, before) = (
        count(&store.connection, lowest),
        count(&store.connection, highest),
    );
    let changes = store.connection.total_changes();
    let report = index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    assert_eq!(report.changed, 0);
    assert_eq!(store.connection.total_changes(), changes);
    assert!(
        !has_ids(&store),
        "an unchanged file is not opened for its ID"
    );

    append(&path, fixtures::CLAUDE_MORE);
    let report = index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    assert_eq!(report.changed, 1);
    // The first events are the same rows, so nothing was sent again either.
    assert_eq!(count(&store.connection, lowest), first);
    assert_eq!(
        count(&store.connection, highest) - before,
        report.events as i64
    );
    assert_eq!(has_ids(&store), cfg!(windows));
}

#[test]
fn a_file_id_counts_only_with_the_ident_it_was_saved_with() {
    let home = tempfile::tempdir().unwrap();
    let path = claude_file(home.path());
    let host = host();
    let mut store = Store::in_memory().unwrap();
    write(&path, fixtures::CLAUDE);
    index(&mut store, &host, &roots(home.path()), &redactor(), NOW).unwrap();
    let key = path.to_string_lossy();
    let mut cursor = store.cursor(&host.id, &key).unwrap().unwrap();
    let previous = (cursor.ident.clone(), cursor.offset);
    cursor.file_id = Some("1:2".into());
    store
        .apply(&crate::store::Update {
            previous: Some(&previous),
            host: &host,
            agent: AgentKind::Claude,
            path: &key,
            cursor: &cursor,
            events: &[],
            usage: &[],
            restart: false,
        })
        .unwrap();
    let saved = |store: &Store| store.cursor(&host.id, &key).unwrap().unwrap().file_id;
    assert_eq!(saved(&store).as_deref(), Some("1:2"));
    // An older version moves the cursor to a new file and leaves the ID.
    store
        .connection
        .execute_batch("UPDATE file_cursors SET ident = 'another'")
        .unwrap();
    assert_eq!(saved(&store), None);
}

#[cfg(windows)]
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
