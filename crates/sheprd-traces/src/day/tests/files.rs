use super::*;

#[test]
fn entries_go_to_their_own_day_and_read_back_in_order() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    let (first, second) = (noon("2026-12-29"), noon("2026-12-30"));
    let entries = [
        command(first + 5, "Second"),
        command(second, "Next"),
        command(first, "First"),
    ];
    assert_eq!(append(&dir, &entries).unwrap(), 0);
    let days = days(&dir).unwrap();
    assert_eq!(days, [day_of(first).unwrap(), day_of(second).unwrap()]);
    let read = read(&dir, days[0]).unwrap();
    assert_eq!(read.unreadable, 0);
    assert_eq!(
        read.entries,
        [command(first, "First"), command(first + 5, "Second")]
    );
}

#[test]
fn a_line_a_crash_cut_short_costs_only_itself() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    let at = noon("2026-12-30");
    let day = day_of(at).unwrap();
    append(&dir, &[command(at, "Before")]).unwrap();
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(file(&dir, day))
        .unwrap();
    file.write_all(br#"{"at":1,"kind":"comm"#).unwrap();
    append(&dir, &[command(at + 1, "After")]).unwrap();
    let read = read(&dir, day).unwrap();
    assert_eq!(read.unreadable, 1);
    assert_eq!(
        read.entries,
        [command(at, "Before"), command(at + 1, "After")]
    );
}

#[test]
fn a_full_day_drops_what_comes_after() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    let at = noon("2026-12-30");
    let entries = [command(at, "Fits"), command(at, "DoesNot")];
    let room = serde_json::to_vec(&entries[0]).unwrap().len() as u64 + 1;
    assert_eq!(append_within(&dir, &entries, room).unwrap(), 1);
    assert_eq!(append_within(&dir, &entries, room).unwrap(), 2);
    let read = read(&dir, day_of(at).unwrap()).unwrap();
    assert_eq!(read.entries, entries[..1]);
}

#[test]
fn pruning_keeps_recent_days_and_files_that_are_not_days() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    let today: NaiveDate = "2026-12-30".parse().unwrap();
    let oldest = today - chrono::Days::new(KEEP_DAYS as u64 - 1);
    let expired = today - chrono::Days::new(KEEP_DAYS as u64);
    for day in [today, oldest, expired] {
        append(&dir, &[command(noon(&day.to_string()), "Any")]).unwrap();
    }
    fs::write(dir.join("notes.jsonl"), "").unwrap();
    assert_eq!(prune(&dir, today).unwrap(), 1);
    assert_eq!(days(&dir).unwrap(), [oldest, today]);
    assert!(dir.join("notes.jsonl").exists());
}

#[test]
fn nothing_recorded_is_empty_not_an_error() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    assert!(days(&dir).unwrap().is_empty());
    let read = read(&dir, "2026-12-30".parse().unwrap()).unwrap();
    assert_eq!(read, Day::default());
}

#[cfg(unix)]
#[test]
fn files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    let at = noon("2026-12-30");
    append(&dir, &[command(at, "Any")]).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&file(&dir, day_of(at).unwrap())), 0o600);
}

#[test]
fn events_from_a_newer_build_read_as_unknown() {
    let entry: Entry = serde_json::from_str(r#"{"at":7,"kind":"telepathy","to":"x"}"#).unwrap();
    assert_eq!(entry.event, Event::Unknown);
    let entry: Entry =
        serde_json::from_str(r#"{"at":7,"kind":"scroll","window":1,"scroll":{"in":"new","x":1}}"#)
            .unwrap();
    assert!(matches!(
        entry.event,
        Event::Scroll {
            scroll: Scroll::Unknown,
            ..
        }
    ));
}

#[test]
fn every_kind_round_trips_under_the_name_filters_use() {
    let events = [
        Event::Active { window: None },
        Event::App {
            name: "tab_opened".into(),
            subject: "3".into(),
            detail: None,
        },
        Event::Chat {
            action: "prompt".into(),
            pane: "p".into(),
            chat: Some("c".into()),
            session: Some("s".into()),
        },
        Event::Command {
            window: 1,
            name: "NewTab".into(),
        },
        Event::Place {
            window: 1,
            place: Place::default(),
        },
        Event::Pull(Pull::default()),
        Event::PullAction {
            action: "merge".into(),
            url: "u".into(),
        },
        Event::Scroll {
            window: 1,
            scroll: Scroll::Terminal {
                pane: "p".into(),
                rows: 4,
            },
        },
        Event::Started {
            version: "1".into(),
        },
        Event::Stopped,
        Event::View {
            window: 1,
            view: View::default(),
        },
    ];
    let mut kinds = Vec::new();
    for event in events {
        let entry = Entry { at: 1, event };
        let json = serde_json::to_value(&entry).unwrap();
        assert_eq!(json["kind"], entry.event.kind());
        kinds.push(entry.event.kind());
        assert_eq!(serde_json::from_value::<Entry>(json).unwrap(), entry);
    }
    assert_eq!(kinds, Event::KINDS);
}

#[test]
fn a_change_is_seen_once() {
    let mut seen = Change::default();
    assert!(seen.see(1, "a"));
    assert!(!seen.see(1, "a"));
    assert!(seen.see(2, "a"));
    assert!(seen.see(1, "b"));
    seen.retain(|key| *key == 2);
    assert!(seen.see(1, "b"));
    assert!(!seen.see(2, "a"));
}
