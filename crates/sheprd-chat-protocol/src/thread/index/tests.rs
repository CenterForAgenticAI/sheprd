use super::*;
use crate::{
    EntryKind, Tool, ToolContent, ToolKind, ToolStatus,
    thread::{
        ThreadId,
        file::{Contents, Writer},
    },
};

fn entry(id: u64, text: impl Into<String>) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

fn edit_entry(id: u64, size: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("c{id}"),
            content: vec![ToolContent::Diff {
                new: "+".repeat(size),
                old: Some("-".repeat(size)),
                path: format!("src/f{id}.rs"),
            }],
            kind: ToolKind::Edit,
            locations: vec![format!("src/f{id}.rs")],
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: format!("Edit {id}"),
        }),
    }
}

#[test]
fn indexed_paging_matches_full_contents_and_reads_only_page_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();
    let mut writer = Writer::open(dir.path(), &thread).unwrap();

    // Write ~8 MiB across 500 entries (mixing big diffs and normal messages).
    let mut batch = Vec::new();
    for id in 1..=500u64 {
        if id % 5 == 0 {
            batch.push(edit_entry(id, 32 * 1024));
        } else {
            batch.push(entry(id, format!("message {id}")));
        }
    }
    let refs: Vec<&Entry> = batch.iter().collect();
    writer.append(&refs).unwrap();

    // Update one earlier entry so its latest line sits at the end of the file.
    let updated = entry(495, "updated 495");
    writer.append(&[&updated]).unwrap();

    let file_len = std::fs::metadata(writer.path()).unwrap().len() as usize;
    assert!(file_len > 6 * 1024 * 1024, "expected multi-MiB file");

    let exclude = BTreeSet::new();
    let (indexed_page, bytes_read) = writer
        .page_before_with_stats(EntryId(500), 20, &exclude)
        .unwrap();
    let full_page = Contents::read(writer.path())
        .unwrap()
        .page_before(EntryId(500), 20, &exclude);

    assert_eq!(indexed_page, full_page);
    assert!(
        bytes_read < file_len / 10,
        "indexed read ({bytes_read} B) should read a tiny fraction of file ({file_len} B)"
    );

    // Freshly reopened Writer scans once and serves identical pages.
    let mut reopened = Writer::open(dir.path(), &thread).unwrap();
    let reopened_page = reopened.page_before(EntryId(500), 20, &exclude).unwrap();
    assert_eq!(reopened_page.entries, full_page.entries);
    assert_eq!(reopened_page.has_more, full_page.has_more);
    assert_eq!(reopened_page.trimmed, full_page.trimmed);
}

#[test]
fn read_entries_fetches_only_requested_ids() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();
    let mut writer = Writer::open(dir.path(), &thread).unwrap();
    let entries: Vec<Entry> = (1..=50).map(|id| entry(id, format!("e{id}"))).collect();
    let refs: Vec<&Entry> = entries.iter().collect();
    writer.append(&refs).unwrap();

    let fetched = writer.read_entries(&[EntryId(40), EntryId(10)]).unwrap();
    assert_eq!(fetched, vec![entry(10, "e10"), entry(40, "e40")]);
}

#[test]
fn overlapping_and_repeated_trim_markers_merge_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();
    let mut writer = Writer::open(dir.path(), &thread).unwrap();

    // Keep entries on both sides so `Index::entries` is non-empty when merging.
    let e1 = entry(1, "first");
    let e10 = entry(10, "tenth");
    let huge = entry(5, "x".repeat(MAX_LINE + 1024));
    writer.append(&[&e1, &huge, &huge, &e10]).unwrap();

    // Also append overlapping trimmed markers directly and verify Index::scan
    // handles duplicate/overlapping ranges without panicking.
    let mut raw = std::fs::read_to_string(writer.path()).unwrap();
    raw.push_str("{\"line\":\"trimmed\",\"from\":4,\"to\":6}\n");
    raw.push_str("{\"line\":\"trimmed\",\"from\":5,\"to\":7}\n");
    std::fs::write(writer.path(), raw).unwrap();

    let mut reopened = Writer::open(dir.path(), &thread).unwrap();
    let page = reopened
        .page_before(EntryId(10), 20, &BTreeSet::new())
        .unwrap();
    assert_eq!(page.entries, vec![e1]);
    assert!(!page.has_more);
    assert!(page.trimmed);
}

#[test]
fn an_outline_names_prompts_alike_from_a_written_and_a_scanned_index() {
    let user = |id: u64, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            files: 0,
            guest: None,
            note: None,
            text: text.into(),
        },
    };
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();
    let mut writer = Writer::open(dir.path(), &thread).unwrap();
    let entries = [
        user(1, "one"),
        edit_entry(2, 64),
        entry(3, "reply one"),
        entry(4, "more"),
        user(5, "shown live"),
        entry(6, "its reply"),
        user(7, "seven"),
        entry(9, "reply seven"),
        user(10, "ten"),
    ];
    writer.append(&entries.iter().collect::<Vec<_>>()).unwrap();
    writer.append(&[&entry(3, "reply one, whole")]).unwrap();

    let exclude = BTreeSet::from([EntryId(5)]);
    let (written, gap) = writer.outline_before(EntryId(8), &exclude).unwrap();
    assert_eq!(gap, None);
    let (marked, _) = writer
        .outline_before_with_briefs(EntryId(8), &exclude, |text| text == "one")
        .unwrap();
    assert!(!marked[0].is_personal());
    assert!(marked[1].is_personal());
    let named: Vec<_> = written
        .iter()
        .map(|turn| (turn.id.0, turn.label.as_str(), turn.summary.as_str()))
        .collect();
    // The last prompt's reply came after the boundary.
    assert_eq!(
        named,
        [(1, "one", "reply one, whole"), (7, "seven", "reply seven")]
    );
    let mut reopened = Writer::open(dir.path(), &thread).unwrap();
    assert_eq!(
        reopened.outline_before(EntryId(8), &exclude).unwrap(),
        (written, None)
    );
}

#[test]
fn an_outline_counts_the_prompts_trimming_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();
    let mut writer = Writer::open(dir.path(), &thread).unwrap();
    let mut entries = Vec::new();
    for turn in 0..20u64 {
        entries.push(Entry {
            id: EntryId(turn * 2 + 1),
            kind: EntryKind::User {
                files: 0,
                guest: None,
                note: None,
                text: format!("prompt {turn}"),
            },
        });
        entries.push(entry(turn * 2 + 2, "x".repeat(100)));
    }
    writer.append(&entries.iter().collect::<Vec<_>>()).unwrap();
    // Twice: the second trim adds to the count of the first.
    for budget in [3000, 1500] {
        writer.trim_to(budget).unwrap();
        let outline = writer
            .outline_before(EntryId(100), &BTreeSet::new())
            .unwrap();
        let (turns, gap) = &outline;
        let gap = gap.unwrap();
        assert_eq!((gap.after, gap.unnamed), (EntryId(1), 0));
        assert_eq!(turns[0].label, "prompt 0");
        assert_eq!(
            turns.len() + gap.deleted.unwrap(),
            20,
            "every prompt counts once"
        );
        let mut reopened = Writer::open(dir.path(), &thread).unwrap();
        assert_eq!(
            reopened
                .outline_before(EntryId(100), &BTreeSet::new())
                .unwrap(),
            outline
        );
    }
}

#[test]
fn a_run_an_older_program_trimmed_leaves_an_uncounted_gap() {
    let dir = tempfile::tempdir().unwrap();
    let thread = ThreadId::random();
    let path = crate::thread::transcript_path(dir.path(), &thread);
    let prompt = |id: u64| {
        format!(
            r#"{{"line":"entry","entry":{{"id":{id},"kind":{{"type":"user","text":"p{id}"}}}}}}"#
        )
    };
    let gap = |trimmed: &str| {
        std::fs::write(&path, format!("{trimmed}\n{}\n{}\n", prompt(1), prompt(9))).unwrap();
        Writer::open(dir.path(), &thread)
            .unwrap()
            .outline_before(EntryId(100), &BTreeSet::new())
            .unwrap()
            .1
    };
    assert_eq!(
        gap(r#"{"line":"trimmed","from":2,"to":8}"#),
        Some(OutlineGap {
            after: EntryId(1),
            deleted: None,
            unnamed: 0,
        })
    );
    // An output too large to keep is no missing prompt, nor is a long reply.
    assert_eq!(gap(r#"{"line":"trimmed","from":2,"to":2}"#), None);
    assert_eq!(
        gap(r#"{"line":"trimmed","from":2,"to":8,"prompts":0}"#),
        None
    );
}

#[test]
fn an_outline_past_its_cap_counts_the_prompts_it_does_not_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::open(dir.path(), &ThreadId::random()).unwrap();
    let entries: Vec<Entry> = (1..=MAX_OUTLINE_TURNS as u64 + 3)
        .map(|id| Entry {
            id: EntryId(id),
            kind: EntryKind::User {
                files: 0,
                guest: None,
                note: None,
                text: "q".into(),
            },
        })
        .collect();
    writer.append(&entries.iter().collect::<Vec<_>>()).unwrap();
    let (turns, gap) = writer
        .outline_before(EntryId(u64::MAX), &BTreeSet::new())
        .unwrap();
    assert_eq!(turns.len(), MAX_OUTLINE_TURNS);
    assert_eq!((turns[0].id, turns[1].id), (EntryId(1), EntryId(5)));
    assert_eq!(
        gap,
        Some(OutlineGap {
            after: EntryId(1),
            deleted: Some(0),
            unnamed: 3
        })
    );
}
