//! The visible chart reads today's activity on each change and the year only
//! now and then: an agent writing reran a year-long aggregate every line.

use super::*;
use crate::traces::service::ActivityCache;
use sheprd_traces::{Host, Store, redact::Redactor};
use std::time::{Duration, Instant};

fn prompt(at: chrono::DateTime<chrono::Utc>) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "type": "user", "timestamp": at.to_rfc3339(),
            "message": {"content": "fixture prompt"}
        })
    )
}

fn messages(activity: &[Activity]) -> i64 {
    activity.iter().map(|row| row.messages).sum()
}

#[test]
fn today_follows_every_change_and_earlier_days_the_next_full_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private/traces.sqlite3");
    let logs = dir.path().join("sessions");
    std::fs::create_dir(&logs).unwrap();
    let now = chrono::Utc::now();
    let host = Host {
        id: Host::id_of("fixture"),
        label: "fixture".into(),
        user: "me@fixture".into(),
        os: "test".into(),
    };
    let roots = [sheprd_traces::Root {
        agent: AgentKind::Claude,
        dir: logs.clone(),
    }];
    let mut store = Store::open(&path).unwrap();
    let index = |store: &mut Store| {
        sheprd_traces::index(store, &host, &roots, &Redactor::new(None), NOW).unwrap();
    };
    std::fs::write(logs.join("today.jsonl"), prompt(now)).unwrap();
    index(&mut store);

    let mut cache = ActivityCache::default();
    let start = Instant::now();
    let ms = now.timestamp_millis();
    let first = cache.read(&store, None, start, ms).unwrap();
    assert_eq!(messages(&first), 1);

    // Another prompt today shows at the next change.
    std::fs::write(logs.join("today.jsonl"), prompt(now).repeat(2)).unwrap();
    // One replicated into an earlier day waits for the next full read.
    std::fs::write(
        logs.join("earlier.jsonl"),
        prompt(now - chrono::Duration::days(3)),
    )
    .unwrap();
    index(&mut store);
    let soon = cache
        .read(&store, None, start + Duration::from_secs(1), ms)
        .unwrap();
    assert_eq!(messages(&soon), 2);

    let later = cache
        .read(&store, None, start + Duration::from_secs(61), ms)
        .unwrap();
    assert_eq!(messages(&later), 3);
    let next = start + Duration::from_secs(62);
    assert!(
        cache
            .read(&store, Some(vec![]), next, ms)
            .unwrap()
            .is_empty()
    );
    assert_eq!(messages(&cache.read(&store, None, next, ms).unwrap()), 3);

    // The retry must reload the earlier backfill even when the database
    // recovers before the deadline and an unrelated change triggers a read.
    let mut retry = ActivityCache::unavailable(next);
    assert!(!retry.expired(next + Duration::from_secs(9)));
    assert!(retry.expired(next + Duration::from_secs(10)));
    assert_eq!(messages(&retry.read(&store, None, next, ms).unwrap()), 3);
    assert!(!retry.expired(next + Duration::from_secs(10)));
    assert!(retry.expired(next + Duration::from_secs(60)));
}
