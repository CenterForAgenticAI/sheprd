use crate::sync::retention::{MAX_AGE, floor, prune};
use crate::sync::tests::*;
use rusqlite::{Connection, params};

fn scalar(store: &Store, sql: &str) -> i64 {
    store
        .connection
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

fn expire(store: &mut Store, bytes: i64, now: i64) {
    let tx = store.connection.transaction().unwrap();
    prune(&tx, now, bytes).unwrap();
    tx.commit().unwrap();
}

fn replace(a: &mut Store, dir: &tempfile::TempDir, host: &Host, root: &Root, text: &str) {
    let tmp = dir.path().join("new");
    fs::write(
        &tmp,
        format!(
            "{}\n",
            serde_json::json!({"type":"user","message":{"content":text}})
        ),
    )
    .unwrap();
    fs::rename(tmp, dir.path().join("session.jsonl")).unwrap();
    index(
        a,
        host,
        std::slice::from_ref(root),
        &Redactor::new(None),
        NOW,
    )
    .unwrap();
}

fn first(store: &Store) -> String {
    let s = &store.sessions(None, 1).unwrap()[0];
    store.events(&s.id, 0, 1).unwrap()[0].text.clone()
}

#[test]
fn ranges_preserve_replaced_and_forwarded_bytes_and_conflicts() {
    let [mut a, mut b, mut c] = [(); 3].map(|_| Store::in_memory().unwrap());
    let (dir, host, root) = source(&mut a, "A", 2);
    let original = a.sync_request("B").unwrap();
    assert_eq!(
        scalar(
            &a,
            "SELECT count(*) FROM trace_journal WHERE json_array_length(payload,'$.range')=2 AND instr(payload,'A message 1')=0"
        ),
        1
    );
    replace(&mut a, &dir, &host, &root, "new");
    let batch = a.sync_request("B").unwrap();
    let wire: serde_json::Value = serde_json::from_slice(&encode(&batch).unwrap()).unwrap();
    assert!(wire["push"]["records"][0].get("range").is_none());
    assert_eq!(wire["protocol"], 3);
    assert_eq!(
        wire["push"]["records"][0],
        serde_json::to_value(original).unwrap()["push"]["records"][0]
    );
    converge(&mut a, &mut b, "B");
    assert_eq!(first(&b), "new");
    assert_eq!(
        journal::at(&b.connection, 1).unwrap().events[0].text,
        "A message 0"
    );
    let mut replay: Batch = serde_json::from_value(wire["push"].clone()).unwrap();
    replay.records[0].events[0].text = "conflict".into();
    {
        let tx = b.connection.transaction().unwrap();
        assert!(matches!(
            storage::import(&tx, &replay),
            Err(crate::Error::Sync(Error::Conflict))
        ));
    }
    converge(&mut b, &mut c, "C");
    assert_eq!(first(&c), "new");
    assert_eq!(log_len(&a), 0);
    let tx = a.connection.transaction().unwrap();
    storage::import(&tx, &replay).unwrap();
    tx.commit().unwrap();
    assert_eq!(first(&a), "new");
}

#[test]
fn served_cursor_requires_an_offer_and_all_routes_must_ack() {
    let [mut a, mut b, mut c] = [(); 3].map(|_| Store::in_memory().unwrap());
    let _files = source(&mut a, "A", 3);
    step(&mut b, &mut a, "A");
    let mut request = serde_json::to_value(b.sync_request("A").unwrap()).unwrap();
    request["pull"] = 1.into();
    assert!(
        a.sync_respond(serde_json::from_value(request).unwrap())
            .is_err()
    );
    assert_eq!(log_len(&a), 1);
    converge(&mut a, &mut c, "C");
    assert_eq!(log_len(&a), 1);
    step(&mut b, &mut a, "A");
    assert_eq!(log_len(&a), 1, "a sent reply isn't an acknowledgement");
    let mut spoof = serde_json::to_value(b.sync_request("A").unwrap()).unwrap();
    spoof["sender"] = storage::identity(&c.connection).unwrap().into();
    let reset = a
        .sync_respond(serde_json::from_value(spoof).unwrap())
        .unwrap();
    assert_eq!(
        serde_json::to_value(reset).unwrap()["body"]["type"],
        "reset"
    );
    assert_eq!(log_len(&a), 1);
    converge(&mut b, &mut a, "A");
    assert_eq!(log_len(&a), 1, "the new caller pins its own cursor");
    expire(&mut a, 0, 0);
    assert_eq!(log_len(&a), 0);
    assert_eq!(storage::journal_end(&a.connection).unwrap(), 1);
}

#[test]
fn stale_initiator_and_server_resume_after_caps_and_lost_reply() {
    let [mut a, mut b, mut c] = [(); 3].map(|_| Store::in_memory().unwrap());
    let (dir, host, root) = source(&mut a, "A", 3);
    step(&mut b, &mut a, "A");
    step(&mut a, &mut c, "C");
    let old = b.sync_peers().unwrap()[0].replica.clone();
    replace(&mut a, &dir, &host, &root, "new");
    let created = scalar(&a, "SELECT min(created) FROM trace_journal");
    expire(&mut a, i64::MAX, created + MAX_AGE - 1);
    assert_eq!(log_len(&a), 2);
    expire(&mut a, 1, 0);
    assert_eq!(log_len(&a), 0);
    assert_eq!(floor(&a.connection).unwrap(), 2);
    assert!(step(&mut b, &mut a, "A"));
    assert_ne!(b.sync_peers().unwrap()[0].replica, old);
    let lost = a.sync_respond(b.sync_request("A").unwrap()).unwrap();
    replace(&mut a, &dir, &host, &root, "latest");
    let retry = a.sync_respond(b.sync_request("A").unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(lost).unwrap()["body"]["batch"],
        serde_json::to_value(retry).unwrap()["body"]["batch"]
    );
    converge(&mut b, &mut a, "A");
    converge(&mut a, &mut c, "C");
    for store in [&a, &b, &c] {
        assert_eq!(first(store), "latest");
    }
    let ends = [&a, &b, &c].map(|s| storage::journal_end(&s.connection).unwrap());
    converge(&mut c, &mut b, "B");
    converge(&mut b, &mut a, "A");
    converge(&mut a, &mut c, "C");
    assert_eq!(
        ends,
        [&a, &b, &c].map(|s| storage::journal_end(&s.connection).unwrap())
    );
}

#[test]
fn age_cap_and_paged_snapshot_survive_reopen_and_new_appends() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("private/db");
    let mut a = Store::open(&path).unwrap();
    let mut b = Store::in_memory().unwrap();
    let count = MAX_RECORDS * MAX_EVENTS + 1;
    let (dir, host, root) = source(&mut a, "A", count);
    let created = scalar(&a, "SELECT max(created) FROM trace_journal");
    expire(&mut a, i64::MAX, created + MAX_AGE);
    assert_eq!(log_len(&a), 0);
    step(&mut a, &mut b, "B");
    step(&mut a, &mut b, "B");
    drop(a);
    let mut a = Store::open(&path).unwrap();
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("session.jsonl"))
        .unwrap();
    writeln!(
        file,
        "{}",
        serde_json::json!({"type":"user","message":{"content":"after"}})
    )
    .unwrap();
    index(&mut a, &host, &[root], &Redactor::new(None), NOW).unwrap();
    converge(&mut a, &mut b, "B");
    assert_eq!(b.sessions(None, 1).unwrap()[0].messages, count as i64 + 1);
    assert_eq!(log_len(&a), 0);
    assert_eq!(
        storage::journal_end(&a.connection).unwrap(),
        MAX_RECORDS as i64 + 2
    );
}

#[test]
fn migration_is_atomic_preserves_positions_and_enables_reclamation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private/db");
    let mut a = Store::open(&path).unwrap();
    let (files, host, root) = source(&mut a, "A", 1);
    replace(&mut a, &files, &host, &root, "replacement");
    let before = [1, 2].map(|pos| journal::at(&a.connection, pos).unwrap());
    a.connection.execute_batch("DROP TRIGGER trace_first_session; DROP TABLE trace_streams; DROP TABLE trace_retention; DROP TABLE trace_journal;
        CREATE TABLE trace_journal(position INTEGER PRIMARY KEY AUTOINCREMENT,origin TEXT NOT NULL,sequence INTEGER NOT NULL,payload TEXT NOT NULL,UNIQUE(origin,sequence));
        PRAGMA user_version=4; PRAGMA auto_vacuum=NONE; VACUUM;").unwrap();
    for r in &before {
        a.connection
            .execute(
                "INSERT INTO trace_journal(origin,sequence,payload) VALUES(?1,?2,?3)",
                params![r.origin, r.sequence, serde_json::to_string(r).unwrap()],
            )
            .unwrap();
    }
    a.connection
        .execute(
            "UPDATE trace_journal SET payload='broken' WHERE position=2",
            [],
        )
        .unwrap();
    drop(a);
    assert!(Store::open(&path).is_err());
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert!(!db.table_exists(None, "trace_streams").unwrap());
    db.execute(
        "UPDATE trace_journal SET payload=?1 WHERE position=2",
        [serde_json::to_string(&before[1]).unwrap()],
    )
    .unwrap();
    drop(db);
    for _ in 0..2 {
        let a = Store::open(&path).unwrap();
        assert_eq!(scalar(&a, "PRAGMA auto_vacuum"), 2);
        assert_eq!(
            [1, 2].map(|pos| journal::at(&a.connection, pos).unwrap()),
            before
        );
        assert_eq!(scalar(&a, "SELECT count(session_id) FROM trace_journal"), 1);
        assert_eq!(first(&a), "replacement");
    }
}

#[test]
fn migration_drops_old_entries_unread_and_peers_recover() {
    let [mut a, mut b] = [(); 2].map(|_| Store::in_memory().unwrap());
    let (files, host, root) = source(&mut a, "A", 1);
    for text in ["second", "third", "newest"] {
        replace(&mut a, &files, &host, &root, text);
    }
    let end = storage::journal_end(&a.connection).unwrap();
    let records = (1..=end)
        .map(|position| journal::at(&a.connection, position).unwrap())
        .collect::<Vec<_>>();
    a.connection
        .execute_batch(
            "DROP TRIGGER trace_first_session; DROP TABLE trace_streams;
            DROP TABLE trace_retention; DROP TABLE trace_journal;
            CREATE TABLE trace_journal(position INTEGER PRIMARY KEY AUTOINCREMENT,
                origin TEXT NOT NULL,sequence INTEGER NOT NULL,payload TEXT NOT NULL,
                UNIQUE(origin,sequence));",
        )
        .unwrap();
    for (index, record) in records.iter().enumerate() {
        // Only an entry that is kept has to be readable.
        let payload = if index == 0 {
            "unread".to_owned()
        } else {
            serde_json::to_string(record).unwrap()
        };
        a.connection
            .execute(
                "INSERT INTO trace_journal(origin,sequence,payload) VALUES(?1,?2,?3)",
                params![record.origin, record.sequence, payload],
            )
            .unwrap();
    }
    let tx = a.connection.transaction().unwrap();
    journal::migrate_within(&tx, 1).unwrap();
    tx.commit().unwrap();
    assert_eq!(log_len(&a), 1);
    assert_eq!(floor(&a.connection).unwrap(), end - 1);
    assert_eq!(storage::journal_end(&a.connection).unwrap(), end);
    assert_eq!(first(&a), "newest");
    converge(&mut a, &mut b, "B");
    assert_eq!(first(&b), "newest");
    replace(&mut a, &files, &host, &root, "after");
    assert!(storage::journal_end(&a.connection).unwrap() > end);
    converge(&mut a, &mut b, "B");
    assert_eq!(first(&b), "after");
}

#[test]
fn reclaimed_pages_shrink_the_file_without_removing_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private/db");
    let mut store = Store::open(&path).unwrap();
    assert_eq!(scalar(&store, "PRAGMA auto_vacuum"), 2);
    let (files, host, root) = source(&mut store, "A", 500);
    replace(&mut store, &files, &host, &root, "keep me");
    expire(&mut store, 0, 0);
    let pages = scalar(&store, "PRAGMA page_count");
    assert!(scalar(&store, "PRAGMA freelist_count") > 0);
    crate::sync::retention::reclaim(&store.connection);
    assert!(scalar(&store, "PRAGMA page_count") < pages);
    drop(store);
    assert_eq!(first(&Store::open(&path).unwrap()), "keep me");
}

#[test]
fn recovery_forwards_usage_and_handles_an_empty_replacement() {
    let [mut a, mut b, mut c] = [(); 3].map(|_| Store::in_memory().unwrap());
    let (dir, host, root) = source(&mut a, "A", 1);
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("session.jsonl"))
        .unwrap();
    writeln!(file,"{}",serde_json::json!({"type":"assistant","timestamp":"2026-11-17T10:00:05.000Z",
        "message":{"role":"assistant","id":"m1","model":"test","content":[],"usage":{"input_tokens":10,"output_tokens":5}}})).unwrap();
    drop(file);
    index(
        &mut a,
        &host,
        std::slice::from_ref(&root),
        &Redactor::new(None),
        NOW,
    )
    .unwrap();
    assert_eq!(scalar(&a, "SELECT sum(input) FROM usage"), 10);
    expire(&mut a, 0, 0);
    converge(&mut b, &mut a, "A");
    converge(&mut b, &mut c, "C");
    assert_eq!(scalar(&c, "SELECT sum(input) FROM usage"), 10);
    replace(&mut a, &dir, &host, &root, "");
    expire(&mut a, 0, 0);
    converge(&mut c, &mut a, "A");
    converge(&mut b, &mut c, "C");
    for store in [&a, &b, &c] {
        assert_eq!(scalar(store, "SELECT count(*) FROM usage"), 0);
        assert_eq!(scalar(store, "SELECT count(*) FROM events"), 0);
        assert_eq!(scalar(store, "SELECT count(*) FROM sessions"), 1);
    }
}

#[test]
fn snapshot_witnesses_resume_at_the_byte_limit_without_skipping_ticks() {
    let mut store = Store::in_memory().unwrap();
    let _files = source(&mut store, "A", 1);
    expire(&mut store, 0, 0);
    let tx = store.connection.transaction().unwrap();
    // Escaping a valid native ID makes bytes bind before the record limit.
    tx.execute("UPDATE sessions SET native_id=?1", ["\u{1}".repeat(4096)])
        .unwrap();
    tx.execute("UPDATE trace_replica SET clock=?1", [MAX_RECORDS as i64])
        .unwrap();
    let mut stream = snapshot::Stream::start(&tx).unwrap();
    let mut ticks = 0;
    let mut events = 0;
    for _ in 0..=MAX_RECORDS {
        let batch = stream.export(&tx).unwrap();
        protocol::validate(&batch).unwrap();
        if !batch.more {
            break;
        }
        assert!(!batch.records.is_empty() && batch.records.len() < MAX_RECORDS);
        let mut bytes = 0;
        for record in &batch.records {
            bytes += serde_json::to_vec(record).unwrap().len();
            if record.generation.replica == uuid::Uuid::nil().to_string() {
                ticks += 1;
                assert_eq!(record.version.clock, ticks);
                assert_eq!(record.sequence, ticks);
            } else {
                assert_eq!(ticks, MAX_RECORDS as i64);
                events += record.events.len();
            }
        }
        assert!(bytes <= BATCH_BYTES);
        stream.advance(&tx, batch.through).unwrap();
    }
    assert_eq!(events, 1);
}

#[test]
fn legacy_clock_and_sequence_checks_hold_across_snapshot_and_tail() {
    let mut a = Store::in_memory().unwrap();
    let (dir, host, root) = source(&mut a, "A", 1);
    for i in 0..MAX_RECORDS + 2 {
        replace(&mut a, &dir, &host, &root, &format!("revision-{i}"));
    }
    expire(&mut a, 0, 0);
    let tx = a.connection.transaction().unwrap();
    let mut stream = snapshot::Stream::start(&tx).unwrap();
    // A relay can itself be pruned between the metadata-only first
    // page and the first real session. Its next hop must not see a gap.
    let mut relay = Store::in_memory().unwrap();
    let mut downstream = Store::in_memory().unwrap();
    let (mut clock, mut sequence) = (0, 0);
    let mut origin = None;
    let mut texts = vec![];
    for _ in 0..4 {
        let batch = stream.export(&tx).unwrap();
        protocol::validate(&batch).unwrap();
        let import = relay.connection.transaction().unwrap();
        storage::import(&import, &batch).unwrap();
        import.commit().unwrap();
        if sequence == 0 {
            assert_eq!(batch.records.len(), MAX_RECORDS);
            for (i, record) in batch.records.iter().enumerate() {
                assert_eq!(record.version.clock, i as i64 + 1);
                assert_eq!(record.generation.replica, uuid::Uuid::nil().to_string());
                assert!(record.events.is_empty() && record.usage.is_empty());
            }
            assert!(relay.sessions(None, 1).unwrap().is_empty());
            expire(&mut relay, 0, 0);
        }
        converge(&mut relay, &mut downstream, "downstream");
        for record in &batch.records {
            assert_eq!(origin.get_or_insert(record.origin.clone()), &record.origin);
            assert_eq!(record.sequence, sequence + 1);
            assert!(record.version.clock <= clock + 1);
            clock = clock.max(record.version.clock);
            sequence += 1;
            texts.extend(record.events.iter().map(|e| e.text.clone()));
        }
        stream.advance(&tx, batch.through).unwrap();
        if !batch.more {
            break;
        }
    }
    assert_eq!(texts, [format!("revision-{}", MAX_RECORDS + 1)]);
    assert_eq!(first(&downstream), texts[0]);
    tx.commit().unwrap();
    replace(&mut a, &dir, &host, &root, "tail");
    let batch = stream.export(&a.connection).unwrap();
    let record = &batch.records[0];
    assert_eq!(Some(&record.origin), origin.as_ref());
    assert_eq!(record.sequence, sequence + 1);
    assert_eq!(record.version.clock, clock + 1);
    assert_eq!(record.events[0].text, "tail");
}

#[test]
fn forged_and_delayed_replies_cannot_move_a_new_stream() {
    let [mut a, mut b] = [(); 2].map(|_| Store::in_memory().unwrap());
    let _files = source(&mut a, "A", 1);
    step(&mut a, &mut b, "B");
    let request = a.sync_request("B").unwrap();
    let reply = b
        .sync_respond(decode(&encode(&request).unwrap()).unwrap())
        .unwrap();
    let mut forged = serde_json::to_value(&reply).unwrap();
    forged["body"]["accepted"] = i64::MAX.into();
    assert!(matches!(
        a.sync_complete("B", &request, serde_json::from_value(forged).unwrap(), NOW),
        Err(crate::Error::Sync(Error::Correlation))
    ));
    assert_eq!(log_len(&a), 1);
    let mut rebuilt = Store::in_memory().unwrap();
    step(&mut a, &mut rebuilt, "B");
    assert!(matches!(
        a.sync_complete("B", &request, reply, NOW),
        Err(crate::Error::Sync(Error::Correlation))
    ));
    assert_eq!(log_len(&a), 1);
    converge(&mut a, &mut rebuilt, "B");
    assert_eq!(first(&rebuilt), "A message 0");
}
