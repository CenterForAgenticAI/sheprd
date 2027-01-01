#![allow(clippy::unwrap_used)]

use super::*;
use chrono::Utc;
use sheprd_machine_broker_client::protocol::{LogNote, LogResult, Owner, OwnerContext, OwnerKind};

const CLOCK: Clock<Utc> = Clock {
    zone: Utc,
    twelve_hour: false,
};
/// Noon.
const NOW: u64 = 1_800_014_400_000;

fn entry(id: i64, level: LogLevel, command: Option<&str>, minutes_ago: u64) -> LogEntry {
    LogEntry {
        id,
        at_ms: NOW - minutes_ago * MINUTE_MS,
        owner: Owner::new("a", "Claude", OwnerKind::Agent).unwrap(),
        sent_from: None,
        note: LogNote {
            level,
            message: "Free up disk space".into(),
            command: command.map(str::to_owned),
            host: command.map(|_| "db-01".to_owned()),
            folder: None,
            task: None,
        },
        result: None,
        finished_ms: None,
    }
}

fn ended(mut entry: LogEntry, ok: bool, exit_code: Option<i32>, said: Option<&str>) -> LogEntry {
    entry.result = Some(LogResult {
        ok,
        exit_code,
        message: said.map(str::to_owned),
    });
    entry.finished_ms = Some(entry.at_ms + 1500);
    entry
}

fn log(entries: Vec<LogEntry>) -> AgentLog {
    AgentLog {
        entries,
        ..AgentLog::default()
    }
}

#[test]
fn a_result_is_only_what_the_agent_said() {
    use LogLevel::{Destructive, Info};
    let rm = |minutes| entry(1, Destructive, Some("rm -rf x"), minutes);
    let cases = [
        (rm(2), Some("Running")),
        (rm(61), Some("No result")),
        (ended(rm(2), true, Some(0), None), Some("Done")),
        (
            ended(rm(2), true, None, Some("214 GB")),
            Some("Done · 214 GB"),
        ),
        (
            ended(rm(2), true, None, Some("Everything older is gone now")),
            Some("Done"),
        ),
        (
            ended(rm(2), false, Some(1), Some("denied")),
            Some("Failed · exit 1"),
        ),
        (ended(rm(2), false, None, None), Some("Failed")),
        (entry(1, Info, None, 90), None),
    ];
    for (entry, expected) in cases {
        assert_eq!(Row::new(&entry, NOW).outcome().as_deref(), expected);
    }
}

#[test]
fn filters_add_up_and_what_is_left_out_is_counted() {
    use LogLevel::{Change, Destructive, Info};
    let mut elsewhere = entry(4, Destructive, Some("DROP TABLE old"), 1);
    elsewhere.owner.label = "Codex".into();
    elsewhere.note.host = Some("localhost".into());
    elsewhere.sent_from = Some("relay-eu".into());
    let log = log(vec![
        elsewhere,
        entry(3, Destructive, Some("rm -rf\n  /var/old"), 2),
        entry(2, Change, Some("systemctl restart x"), 3),
        entry(1, Info, None, 4),
    ]);
    let ids = |filter: Filter| -> Vec<i64> {
        let (rows, more) = rows(&log, &filter, 9, NOW);
        assert_eq!(more, 0);
        rows.iter().map(|row| row.id).collect()
    };
    let level = |level| Filter {
        level: Some(level),
        ..Filter::default()
    };
    assert!(!Filter::default().is_on());
    assert_eq!(ids(Filter::default()), [4, 3, 2, 1]);
    assert_eq!(ids(level(Change)), [4, 3, 2]);
    assert_eq!(ids(level(Destructive)), [4, 3]);
    assert_eq!(
        ids(Filter {
            agent: Some("Claude".into()),
            ..level(Destructive)
        }),
        [3]
    );
    assert_eq!(
        ids(Filter {
            host: Some("relay-eu".into()),
            ..Filter::default()
        }),
        [4]
    );
    assert_eq!(
        ids(Filter {
            search: " VAR rm ".into(),
            ..Filter::default()
        }),
        [3]
    );
    let (first, more) = rows(&log, &Filter::default(), 1, NOW);
    assert_eq!((first.len(), more), (1, 3));
    assert_eq!(first[0].ran_on.as_deref(), Some("relay-eu"));
    assert_eq!(agents(&log), ["Claude", "Codex"]);
    assert_eq!(hosts(&log), ["db-01", "relay-eu"]);
    assert_eq!(row(&log, 3, NOW).unwrap().line(), "rm -rf /var/old");
    assert!(row(&log, 9, NOW).is_none());
}

#[test]
fn a_task_is_one_group_per_agent_and_place() {
    let at = |id, task: Option<&str>, worktree: &str| {
        let mut entry = entry(id, LogLevel::Destructive, Some("rm x"), 9);
        entry.note.task = task.map(str::to_owned);
        entry.owner.context = Some(Box::new(
            OwnerContext::new("infra", Some(worktree.into())).unwrap(),
        ));
        entry
    };
    let log = log(vec![
        at(5, Some("Clean up"), "disks"),
        at(4, None, "disks"),
        at(3, Some("Clean up"), "disks"),
        at(2, Some("Clean up"), "other"),
    ]);
    let groups = groups(rows(&log, &Filter::default(), 9, NOW).0);
    let found: Vec<(&str, &str, usize)> = groups
        .iter()
        .map(|group| {
            (
                group.title.as_str(),
                group.detail.as_str(),
                group.destructive,
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("Clean up", "Claude · infra / disks", 2),
            (NO_TASK, "Claude · infra / disks", 1),
            ("Clean up", "Claude · infra / other", 1),
        ]
    );
    assert_eq!(groups[0].rows[1].id, 3);
    assert_eq!(groups[0].rows[1].sender(), "disks");
}

#[test]
fn details_say_when_it_was_logged_and_how_long_it_took() {
    let done = ended(
        entry(1, LogLevel::Change, Some("x"), 60),
        true,
        Some(0),
        None,
    );
    let row = Row::new(&done, NOW);
    assert_eq!(row.logged(&CLOCK, NOW), "11:00:00, before running");
    assert_eq!(row.finished(&CLOCK, NOW).unwrap(), "11:00:01, after 2 s");
    for (ms, said) in [
        (0, "0 s"),
        (59_500, "1 min"),
        (4 * MINUTE_MS, "4 min"),
        (120 * MINUTE_MS, "2 h"),
        (125 * MINUTE_MS, "2 h 5 min"),
    ] {
        assert_eq!(lasted(ms), said);
    }
}

#[test]
fn the_prompt_names_a_socket_only_when_it_is_unusual() {
    let program = "/Applications/Sheprd VM.app/Contents/MacOS/sheprd-machine-broker";
    let usual = prompt_here(program, &paths::default_socket_path().unwrap());
    assert!(usual.contains(program) && !usual.contains("--socket"));
    let other = prompt_here(program, Path::new("/tmp/other.sock"));
    assert!(other.contains("/tmp/other.sock"));
}

#[test]
fn a_host_is_judged_once_something_is_typed() {
    assert_eq!(host_problem(""), None);
    assert_eq!(host_problem("me@server"), None);
    assert!(host_problem("-oProxyCommand=x").is_some());
}
