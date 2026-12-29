use sheprd_chat_protocol::{
    RailTone, disk_watch::DiskListed, load_watch::LoadListed, load_watch::Metric, watch::Listed,
};

use super::*;
use crate::chat::pull_requests::Watching;

fn load(metric: Metric, below: u8) -> LoadListed {
    LoadListed {
        metric,
        below,
        status: "now 71%".into(),
        tone: RailTone::Accent,
    }
}

fn disk() -> DiskListed {
    DiskListed {
        free_gb: 50,
        status: "now 23 GB".into(),
        tone: RailTone::Accent,
    }
}

#[test]
fn everything_a_chat_watches_is_listed_for_people_and_scripts() {
    let url = "https://github.com/acme/app/pull/7";
    let output = chat::watching(&Watching {
        pulls: vec![Listed {
            url: url.into(),
            status: "3 of 12 checks running".into(),
            tone: RailTone::Accent,
            outside: 2,
        }],
        loads: vec![load(Metric::Cpu, 40), load(Metric::Memory, 60)],
        disk: Some(disk()),
    })
    .unwrap();
    assert_eq!(output.status, 0);
    assert_eq!(
        output.json,
        serde_json::json!({
            "watching": [{ "url": url, "status": "3 of 12 checks running", "outside": 2 }],
            "cpu": { "below": 40, "status": "now 71%" },
            "memory": { "below": 60, "status": "now 71%" },
            "disk": { "free_gb": 50, "status": "now 23 GB" },
        })
    );
    let lines: Vec<_> = output.text.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[0],
        format!("{url}  3 of 12 checks running, 2 from outside the project not sent")
    );
    assert_eq!(lines[3], "Free disk space of 50 GB  now 23 GB");
}

#[test]
fn a_disk_watch_alone_is_something_watched() {
    let output = chat::watching(&Watching {
        pulls: Vec::new(),
        loads: Vec::new(),
        disk: Some(disk()),
    })
    .unwrap();
    assert_eq!(output.status, 0);
    assert_eq!(
        output.json,
        serde_json::json!({
            "watching": [],
            "disk": { "free_gb": 50, "status": "now 23 GB" },
        })
    );
}

#[test]
fn a_chat_that_watches_nothing_exits_with_nothing() {
    let output = chat::watching(&Watching {
        pulls: Vec::new(),
        loads: Vec::new(),
        disk: None,
    })
    .unwrap();
    assert_eq!(output.status, exit::NOTHING);
    assert_eq!(output.json, serde_json::json!({ "watching": [] }));
}
