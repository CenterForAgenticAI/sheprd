#![allow(clippy::unwrap_used)]
use super::*;
use std::{cell::Cell, fs};

#[test]
fn a_ready_event_queue_cannot_starve_a_scheduled_full_scan() {
    let home = tempfile::tempdir().unwrap();
    let busy = home.path().join("busy.jsonl");
    let missed = home.path().join("missed.jsonl");
    fs::write(
        &busy,
        "{\"type\":\"user\",\"message\":{\"content\":\"busy\"}}\n",
    )
    .unwrap();
    let roots = [Root {
        agent: sheprd_client::herdr::AgentKind::Claude,
        dir: home.path().to_owned(),
    }];
    let host = Host {
        id: Host::id_of("watch-test"),
        label: "box".into(),
        user: "me@box".into(),
        os: "test".into(),
    };
    let mut store = Store::in_memory().unwrap();
    let stop = AtomicBool::new(false);
    let (sender, events) = mpsc::channel();
    for _ in 0..100 {
        sender
            .send(Ok(
                notify::Event::new(notify::EventKind::Any).add_path(busy.clone())
            ))
            .unwrap();
    }
    // Only the prequeued busy-file notifications reach the loop. The clock
    // advances explicitly, so neither OS delivery nor sleeps decide the test.
    let follower = Follower {
        watcher: notify::recommended_watcher(|_: notify::Result<notify::Event>| {}).unwrap(),
        watched: vec![false],
        parents: BTreeSet::new(),
        aliases: Vec::new(),
    };
    let clock = Cell::new(0u64);
    let start = Instant::now();
    let mut first = true;
    let mut found = false;
    watch_loop(
        Scan {
            backend: Backend::Direct(&mut store),
            host: &host,
            roots: &roots,
            redactor: &Redactor::new(None),
            stop: &stop,
            control: None,
        },
        follower,
        events,
        || 0,
        |store, _| {
            if first {
                first = false;
                fs::write(
                    &missed,
                    "{\"type\":\"user\",\"message\":{\"content\":\"missed\"}}\n",
                )
                .unwrap();
            }
            found = store
                .sessions(None, 10)
                .unwrap()
                .iter()
                .any(|session| session.title.as_deref() == Some("missed"));
            if found {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
        || {
            let seconds = clock.get();
            clock.set(seconds + 1);
            if seconds >= 120 {
                stop.store(true, Ordering::Relaxed);
            }
            start + Duration::from_secs(seconds)
        },
    )
    .unwrap();
    assert!(
        found,
        "the busy queue prevented discovery of a file with no event"
    );
}

mod aliases;
#[cfg(target_os = "linux")]
mod reads;

#[test]
fn quit_flushes_prepared_appends_but_settings_changes_discard_them() {
    for cancel in [false, true] {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("logs");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chat.jsonl");
        let roots = [Root {
            agent: sheprd_client::herdr::AgentKind::Claude,
            dir,
        }];
        let host = Host {
            id: Host::id_of("test"),
            label: "test".into(),
            user: "me".into(),
            os: "test".into(),
        };
        let control = WatchControl::default();
        let db = home.path().join("index/traces.sqlite3");
        let writer = crate::StoreWriter::start(&db).unwrap();
        let reader = Store::open_read_only(&db).unwrap().unwrap();
        let (sender, events) = mpsc::channel();
        let follower = Follower {
            watcher: notify::recommended_watcher(|_: notify::Result<notify::Event>| {}).unwrap(),
            watched: vec![false],
            parents: BTreeSet::new(),
            aliases: Vec::new(),
        };
        let send = || {
            sender
                .send(Ok(notify::Event::default().add_path(path.clone())))
                .unwrap()
        };
        let start = Instant::now();
        let calls = Cell::new(0);
        let line = "{\"type\":\"user\",\"message\":{\"content\":\"hello\"}}\n";
        watch_loop(
            Scan {
                backend: Backend::Writer {
                    reader: &reader,
                    writer: &writer.handle(),
                    stop: Some(&control.stopped),
                    cancelled: Some(&control.cancelled),
                },
                host: &host,
                roots: &roots,
                redactor: &Redactor::new(None),
                stop: &control.stopped,
                control: Some(&control),
            },
            follower,
            events,
            || 0,
            |_, _| panic!("no publication while stopping"),
            || {
                let n = calls.get();
                calls.set(n + 1);
                match n {
                    // After initial scan, then after the first file read.
                    0 => {
                        fs::write(&path, line).unwrap();
                        send();
                    }
                    3 => {
                        assert!(reader.sessions(None, 10).unwrap().is_empty());
                        fs::write(&path, line.repeat(2)).unwrap();
                        send();
                    }
                    4 => {
                        // The watcher must already hold both parsed messages.
                        fs::remove_file(&path).unwrap();
                        if cancel {
                            control.cancel()
                        } else {
                            control.shutdown()
                        }
                    }
                    _ => {}
                }
                start
            },
        )
        .unwrap();
        let sessions = reader.sessions(None, 10).unwrap();
        let records: i64 = reader
            .connection
            .query_row("SELECT count(*) FROM trace_journal", [], |r| r.get(0))
            .unwrap();
        if cancel {
            assert!(sessions.is_empty());
            assert_eq!(records, 0);
        } else {
            assert_eq!(sessions[0].messages, 2);
            assert_eq!(records, 1);
        }
        writer.shutdown();
    }
}
