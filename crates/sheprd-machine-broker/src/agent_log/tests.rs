#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_machine_broker_client::protocol::{LogLevel, OwnerContext, OwnerKind};

fn agent(id: &str) -> Owner {
    Owner::new(id, "Claude Code", OwnerKind::Agent)
        .unwrap()
        .with_context(Some(
            OwnerContext::new("infra", Some("disk-cleanup".into())).unwrap(),
        ))
}

fn note(level: LogLevel, command: &str) -> LogNote {
    LogNote {
        level,
        message: "Free some space".into(),
        command: Some(command.into()),
        host: Some("db-01".into()),
        folder: Some("/var".into()),
        task: Some("Clean up db-01".into()),
    }
}

fn done() -> LogResult {
    LogResult {
        ok: true,
        exit_code: Some(0),
        message: Some("Freed 61 GB".into()),
    }
}

#[test]
fn entries_and_results_outlive_the_broker() {
    let dir = crate::test_dir::private_dir();
    let path = dir.path().join("deep/log.sqlite3");
    let keeper = Keeper::open(&path);
    let first = keeper
        .write(
            agent("a"),
            Some("framework".into()),
            note(LogLevel::Destructive, "rm -rf /var/old"),
        )
        .unwrap();
    let finished = keeper.finish(&agent("a"), first.id, done()).unwrap();
    let second = keeper
        .write(agent("b"), None, note(LogLevel::Info, "df -h"))
        .unwrap();
    drop(keeper);

    let keeper = Keeper::open(&path);
    let log = keeper.read(LogQuery::default()).unwrap();
    assert_eq!(log.entries, [second, finished]);
    assert!(!log.truncated && log.problem.is_none());
    let worst = LogQuery {
        level: Some(LogLevel::Change),
        ..LogQuery::default()
    };
    assert_eq!(keeper.read(worst).unwrap().entries.len(), 1);
    let one = LogQuery {
        limit: Some(1),
        ..LogQuery::default()
    };
    assert!(keeper.read(one).unwrap().truncated);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
}

#[test]
fn a_result_is_its_authors_and_final() {
    let dir = crate::test_dir::private_dir();
    let keeper = Keeper::open(&dir.path().join("log.sqlite3"));
    let entry = keeper
        .write(agent("a"), None, note(LogLevel::Change, "reboot"))
        .unwrap();
    let missing = keeper.finish(&agent("a"), 99, done()).unwrap_err();
    let foreign = keeper.finish(&agent("b"), entry.id, done()).unwrap_err();
    assert!(matches!(missing, Error::NotFound(_)));
    assert!(matches!(foreign, Error::NotFound(_)));
    keeper.finish(&agent("a"), entry.id, done()).unwrap();
    let failed = LogResult {
        ok: false,
        ..done()
    };
    assert!(keeper.finish(&agent("a"), entry.id, failed).is_err());
    let log = keeper.read(LogQuery::default()).unwrap();
    assert_eq!(log.entries[0].result, Some(done()));
}

#[test]
fn secrets_never_reach_the_file() {
    let dir = crate::test_dir::private_dir();
    let path = dir.path().join("log.sqlite3");
    let keeper = Keeper::open(&path);
    let entry = keeper
        .write(
            agent("a"),
            None,
            LogNote {
                message: "Log in with password=hunter2".into(),
                ..note(LogLevel::Change, "PGPASSWORD=hunter2 psql")
            },
        )
        .unwrap();
    let report = LogResult {
        message: Some("token: hunter2".into()),
        ..done()
    };
    keeper.finish(&agent("a"), entry.id, report).unwrap();
    drop(keeper);
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(7).any(|window| window == b"hunter2"));
    assert!(bytes.windows(8).any(|window| window == b"[hidden]"));
}

#[test]
fn notes_do_not_push_out_what_was_destroyed() {
    let dir = crate::test_dir::private_dir();
    let mut store = Store::open(&dir.path().join("log.sqlite3"), 0).unwrap();
    let entry = |level| LogEntry {
        id: 0,
        at_ms: 1,
        owner: agent("a"),
        sent_from: None,
        note: note(level, "x"),
        result: None,
        finished_ms: None,
    };
    store.write(entry(LogLevel::Destructive)).unwrap();
    for _ in 0..5 {
        store.write(entry(LogLevel::Info)).unwrap();
    }
    store.prune(3).unwrap();
    let levels: Vec<LogLevel> = store
        .read(LogQuery::default(), 100)
        .unwrap()
        .entries
        .iter()
        .map(|entry| entry.note.level)
        .collect();
    let info = LogLevel::Info;
    assert_eq!(levels, [info, info, info, LogLevel::Destructive]);
}

#[test]
fn a_flood_pushes_out_only_its_own_writers_entries() {
    let dir = crate::test_dir::private_dir();
    let mut store = Store::open(&dir.path().join("log.sqlite3"), 0).unwrap();
    let mut write = |owner, command: &str| {
        let entry = LogEntry {
            id: 0,
            at_ms: 1,
            owner: agent(owner),
            sent_from: None,
            note: note(LogLevel::Destructive, command),
            result: None,
            finished_ms: None,
        };
        store.write(entry).unwrap();
    };
    write("quiet", "drop table a");
    write("quiet", "drop table b");
    for n in 0..20 {
        write("loud", &format!("rm {n}"));
    }
    store.prune(5).unwrap();
    let query = LogQuery::default();
    let kept = store.read(query, 100).unwrap().entries;
    let commands: Vec<&str> = kept
        .iter()
        .filter_map(|entry| entry.note.command.as_deref())
        .collect();
    let expected = ["rm 19", "rm 18", "rm 17", "drop table b", "drop table a"];
    assert_eq!(commands, expected);

    // Reading goes on where the last reply stopped.
    let older = LogQuery {
        before_id: Some(kept[2].id),
        ..query
    };
    assert_eq!(store.read(older, 1).unwrap().entries, kept[3..4]);
}

#[test]
fn a_damaged_log_is_set_aside_and_an_unusable_one_says_so() {
    let dir = crate::test_dir::private_dir();
    let path = dir.path().join("log.sqlite3");
    std::fs::write(&path, vec![7; 8192]).unwrap();
    let keeper = Keeper::open(&path);
    assert!(keeper.read(LogQuery::default()).unwrap().problem.is_none());
    let kept = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .any(|file| file.file_name().to_string_lossy().contains("damaged"));
    assert!(kept);

    let blocked = Keeper::open(&path.join("under-a-file.sqlite3"));
    assert!(blocked.read(LogQuery::default()).unwrap().problem.is_some());
    let refused = blocked.write(agent("a"), None, note(LogLevel::Info, "ls"));
    assert!(refused.is_err());
}
