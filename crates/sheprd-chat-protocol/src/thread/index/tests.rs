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
