use crate::tests::*;
use crate::{Error, Settings, StoreWriter, index_paths_with_writer};

fn journal(store: &Store) -> i64 {
    store
        .connection
        .query_row("SELECT count(*) FROM trace_journal", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn disabled_host_does_not_create_an_index() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("sheprd");
    let local = dir.join("config-gpui.local.toml");
    assert_eq!(Settings::read(&dir).unwrap(), Settings::default());
    write(&local, "[traces]\nenabled = false");
    let settings = Settings::read(&dir).unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    assert!(matches!(
        Store::open_with_settings(&path, settings),
        Err(Error::Disabled)
    ));
    assert!(!path.parent().unwrap().exists());
    write(&local, "[traces]\nreplicate = 1");
    assert!(matches!(Settings::read(&dir), Err(Error::Settings { .. })));
}

#[test]
fn local_only_keeps_usage_and_republishes_changed_sessions_once_on_opt_in() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    let file = claude_file(home.path());
    let roots = roots(home.path());
    write(&file, fixtures::CLAUDE);
    write(
        &home.path().join("config-gpui.local.toml"),
        "[traces]\nreplicate = false",
    );
    let mut store = Store::open_with_settings(&path, Settings::read(home.path()).unwrap()).unwrap();
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    append(&file, fixtures::CLAUDE_MORE);
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    let sessions = store.sessions(None, 10).unwrap();
    assert_eq!(sessions[0].messages, 4);
    assert!(sessions[0].tokens_in > 0);
    assert_eq!(journal(&store), 0);
    assert!(matches!(
        store.sync_request("other"),
        Err(Error::ReplicationDisabled)
    ));
    let mut peer = Store::in_memory().unwrap();
    assert!(matches!(
        store.sync_respond(peer.sync_request("here").unwrap()),
        Err(Error::ReplicationDisabled)
    ));
    drop(store);
    let mut store = Store::open(&path).unwrap();
    let count = journal(&store);
    assert!(count > 0);
    for _ in 0..4 {
        let req = peer.sync_request("here").unwrap();
        let reply = store
            .sync_respond(crate::sync::decode(&crate::sync::encode(&req).unwrap()).unwrap())
            .unwrap();
        if !peer.sync_complete("here", &req, reply, NOW).unwrap() {
            break;
        }
    }
    assert_eq!(peer.sessions(None, 10).unwrap(), sessions);
    drop(store);
    let reopened = Store::open(&path).unwrap();
    assert_eq!(
        crate::sync::storage::journal_end(&reopened.connection).unwrap(),
        count
    );
    assert_eq!(journal(&reopened), 0);
}

#[test]
fn quiet_rescans_and_unfinished_lines_do_not_write_or_journal() {
    let home = tempfile::tempdir().unwrap();
    let file = claude_file(home.path());
    write(&file, fixtures::CLAUDE);
    let mut store = Store::in_memory().unwrap();
    let roots = roots(home.path());
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    assert_eq!(journal(&store), 1);
    let changes = store.connection.total_changes();
    append(&file, "{");
    for time in 1..=3 {
        let report = index(&mut store, &host(), &roots, &redactor(), NOW + time).unwrap();
        assert_eq!(report.changed, 0);
    }
    assert_eq!(store.connection.total_changes(), changes);
    append(&file, "}\n");
    index(&mut store, &host(), &roots, &redactor(), NOW + 4).unwrap();
    assert_eq!(journal(&store), 1);
}

#[test]
fn changed_paths_share_one_writer_commit() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    let files = [
        claude_file(home.path()),
        claude_file(home.path()).with_file_name("second.jsonl"),
    ];
    let store = Store::open(&path).unwrap();
    store.host(&host(), "local", NOW).unwrap();
    let writer = StoreWriter::from_store(store).unwrap();
    let reader = Store::open_read_only(&path).unwrap().unwrap();
    for file in &files {
        write(file, fixtures::CLAUDE);
        append(file, fixtures::CLAUDE_MORE);
    }
    let report = index_paths_with_writer(
        &reader,
        &writer.handle(),
        &host(),
        &roots(home.path()),
        &files,
        &redactor(),
    )
    .unwrap();
    assert_eq!(report.changed, 2);
    assert_eq!(writer.generation(), 1);
    assert_eq!(journal(&reader), 2);
    assert!(
        reader
            .sessions(None, 10)
            .unwrap()
            .iter()
            .all(|s| s.messages == 4)
    );
}

#[test]
fn a_small_commit_stays_in_the_wal_across_a_quiet_interval() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    let wal = path.with_file_name("traces.sqlite3-wal");
    let writer = StoreWriter::start(&path).unwrap();
    let reader = Store::open_read_only(&path).unwrap().unwrap();
    writer
        .handle()
        .write_low(|store| store.host(&host(), "local", NOW))
        .unwrap();
    assert_eq!(reader.local_host_id().unwrap(), Some(host().id));
    let bytes = fs::metadata(&wal).unwrap().len();
    assert!(bytes > 0);
    // Exercise a pause longer than the old 100 ms idle truncation.
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_eq!(fs::metadata(&wal).unwrap().len(), bytes);
    writer.shutdown();
    assert_eq!(fs::metadata(wal).map_or(0, |meta| meta.len()), 0);
}

#[test]
fn a_rejected_file_rolls_back_other_files_and_cursors_in_its_batch() {
    let home = tempfile::tempdir().unwrap();
    let path = claude_file(home.path());
    write(&path, fixtures::CLAUDE);
    write(&path.with_file_name("second.jsonl"), fixtures::CLAUDE);
    let mut store = Store::in_memory().unwrap();
    store
        .connection
        .execute_batch(
            "CREATE TRIGGER reject_second BEFORE INSERT ON file_cursors
         WHEN NEW.path LIKE '%second.jsonl' BEGIN SELECT RAISE(ABORT, 'rejected'); END;",
        )
        .unwrap();
    let roots = roots(home.path());
    assert!(matches!(
        index(&mut store, &host(), &roots, &redactor(), NOW),
        Err(Error::Database(_))
    ));
    assert!(store.sessions(None, 10).unwrap().is_empty());
    assert_eq!(journal(&store), 0);
    store
        .connection
        .execute_batch("DROP TRIGGER reject_second")
        .unwrap();
    assert_eq!(
        index(&mut store, &host(), &roots, &redactor(), NOW)
            .unwrap()
            .changed,
        2
    );
}

#[test]
fn a_stale_replacement_cannot_erase_a_newer_scan() {
    let home = tempfile::tempdir().unwrap();
    let path = claude_file(home.path());
    let host = host();
    let mut store = Store::in_memory().unwrap();
    let roots = roots(home.path());
    write(&path, fixtures::CLAUDE);
    index(&mut store, &host, &roots, &redactor(), NOW).unwrap();
    let key = path.to_string_lossy();
    let cursor = store.cursor(&host.id, &key).unwrap().unwrap();
    let previous = (cursor.ident.clone(), cursor.offset);
    append(&path, fixtures::CLAUDE_MORE);
    index(&mut store, &host, &roots, &redactor(), NOW + 1).unwrap();
    let changes = store.connection.total_changes();
    store
        .apply(&crate::store::Update {
            previous: Some(&previous),
            host: &host,
            agent: AgentKind::Claude,
            path: &key,
            cursor: &cursor,
            events: &[],
            usage: &[],
            restart: true,
        })
        .unwrap();
    assert_eq!(store.connection.total_changes(), changes);
    assert_eq!(
        store.session(&cursor.session_id).unwrap().unwrap().messages,
        4
    );
}

#[test]
fn session_ownership_avoids_full_scans_on_new_and_existing_indexes() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    let file = claude_file(home.path());
    write(&file, fixtures::CLAUDE);
    write(&file.with_file_name("second.jsonl"), fixtures::CLAUDE);
    let mut store = Store::open(&path).unwrap();
    index(&mut store, &host(), &roots(home.path()), &redactor(), NOW).unwrap();
    let sessions = store.sessions(None, 10).unwrap();
    assert_eq!(sessions.len(), 2);

    let check = |store: &Store| {
        let mut query = store
            .connection
            .prepare(crate::sync::storage::OWNS_SESSION)
            .unwrap();
        for (id, expected) in [(sessions[0].id.as_str(), true), ("remote", false)] {
            let owned: bool = query.query_row([id], |row| row.get(0)).unwrap();
            assert_eq!(owned, expected);
        }
        assert_eq!(query.get_status(rusqlite::StatementStatus::FullscanStep), 0);
    };
    check(&store);
    store
        .connection
        .execute_batch("DROP INDEX file_cursors_session")
        .unwrap();
    drop(store);
    check(&Store::open(&path).unwrap());
}

#[test]
fn older_indexes_shed_redundant_trees_and_idle_readers_detect_external_commits() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    let file = claude_file(home.path());
    write(&file, fixtures::CLAUDE);
    let roots = roots(home.path());
    let mut store = Store::open(&path).unwrap();
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    let sessions = store.sessions(None, 10).unwrap();
    let activity = store.activity(0).unwrap();
    store
        .connection
        .execute_batch(
            "CREATE INDEX events_at ON events(at);
         CREATE INDEX events_session_kind ON events(session_id, kind);",
        )
        .unwrap();
    drop(store);

    let mut store = Store::open(&path).unwrap();
    let count: i64 = store
        .connection
        .query_row(
            "SELECT count(*) FROM sqlite_master
         WHERE type='index' AND tbl_name='events' AND sql IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    let reader = Store::open_read_only(&path).unwrap().unwrap();
    let before = reader.data_version().unwrap();
    assert_eq!(reader.sessions(None, 10).unwrap(), sessions);
    assert_eq!(reader.activity(0).unwrap(), activity);
    index(&mut store, &host(), &roots, &redactor(), NOW + 1).unwrap();
    assert_eq!(reader.data_version().unwrap(), before);
    append(&file, fixtures::CLAUDE_MORE);
    index(&mut store, &host(), &roots, &redactor(), NOW + 2).unwrap();
    assert_ne!(reader.data_version().unwrap(), before);
    assert_eq!(reader.sessions(None, 10).unwrap()[0].messages, 4);

    // Older helpers recreate just this one index. Do not make them rebuild
    // it every time they alternate with a new writer.
    store
        .connection
        .execute_batch("CREATE INDEX events_session_kind ON events(session_id, kind);")
        .unwrap();
    let version = reader.data_version().unwrap();
    drop(store);
    let _reopened = Store::open(&path).unwrap();
    assert_eq!(reader.data_version().unwrap(), version);
}

#[test]
fn local_only_backfill_invalidates_cached_peaks_without_journaling() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("traces/traces.sqlite3");
    let mut store = Store::open_with_settings(
        &path,
        Settings {
            enabled: true,
            replicate: false,
        },
    )
    .unwrap();
    let file = claude_file(home.path());
    write(&file, fixtures::CLAUDE);
    let roots = roots(home.path());
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    let mut cache = crate::OverlapCache::default();
    let first = store
        .cached_overlap(&mut cache, NOW, 365, None, None)
        .unwrap();
    assert!(first.daily.iter().any(|day| day.count == 1));
    write(&file.with_file_name("older.jsonl"), fixtures::CLAUDE);
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();
    let next = store
        .cached_overlap(&mut cache, NOW, 365, None, None)
        .unwrap();
    assert!(next.daily.iter().any(|day| day.count == 2));
    assert_eq!(journal(&store), 0);
}

#[test]
fn rotation_during_a_batch_replaces_staged_rows_and_preserves_the_cursor_guard() {
    let home = tempfile::tempdir().unwrap();
    let file = claude_file(home.path());
    let mut store = Store::in_memory().unwrap();
    let roots = roots(home.path());
    let host = host();
    write(&file, fixtures::CLAUDE);
    index(&mut store, &host, &roots, &redactor(), NOW).unwrap();
    let root = roots
        .iter()
        .find(|root| file.starts_with(&root.dir))
        .unwrap();
    let mut batch = crate::scan::Batch::default();
    append(&file, fixtures::CLAUDE_MORE);
    batch
        .prepare(&store, &host, root, &file, &redactor())
        .unwrap();
    write(
        &file,
        "{\"type\":\"user\",\"message\":{\"content\":\"replacement\"}}\n",
    );
    batch
        .prepare(&store, &host, root, &file, &redactor())
        .unwrap();
    let report = batch
        .finish(&mut crate::scan::Backend::Direct(&mut store), &host)
        .unwrap();
    assert_eq!((report.events, report.changed), (1, 1));
    let sessions = store.sessions(None, 10).unwrap();
    assert_eq!(sessions[0].messages, 1);
    assert_eq!(sessions[0].title.as_deref(), Some("replacement"));
    assert_eq!(
        index(&mut store, &host, &roots, &redactor(), NOW)
            .unwrap()
            .changed,
        0
    );
}

#[test]
fn reported_paths_and_directory_walks_share_the_same_cursor() {
    let home = tempfile::tempdir().unwrap();
    let file = claude_file(home.path());
    let roots = roots(home.path());
    let mut store = Store::in_memory().unwrap();
    write(&file, fixtures::CLAUDE);
    index(&mut store, &host(), &roots, &redactor(), NOW).unwrap();

    // Mixed separators on Windows and a redundant component on every OS.
    let reported = home
        .path()
        .join(".claude/projects/-home-me-code-app/./0b5c7d1e.jsonl");
    assert_eq!(file, reported);
    append(&file, fixtures::CLAUDE_MORE);
    let update = crate::index_paths(&mut store, &host(), &roots, &[reported], &redactor()).unwrap();
    assert_eq!(update.changed, 1);
    assert_eq!(store.sessions(None, 10).unwrap()[0].messages, 4);
    assert_eq!(
        index(&mut store, &host(), &roots, &redactor(), NOW)
            .unwrap()
            .changed,
        0
    );
}
