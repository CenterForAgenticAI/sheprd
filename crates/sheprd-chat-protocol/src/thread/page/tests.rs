use super::*;
use crate::{
    Author, Image, ImageType, Tool, ToolKind, ToolStatus,
    thread::file::{Contents, Trimmed},
};

fn message(id: u64, text: impl Into<String>) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

fn image_entry(id: u64, size: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Image {
            author: Author::Agent,
            caption: None,
            image: Image {
                data: "a".repeat(size),
                kind: ImageType::Png,
                id: None,
                byte_len: None,
            },
        },
    }
}

fn diff_entry(id: u64, size: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("c{id}"),
            content: vec![ToolContent::Diff {
                new: "+".repeat(size),
                old: Some("-".repeat(size)),
                path: "src/lib.rs".into(),
            }],
            kind: ToolKind::Edit,
            locations: vec!["src/lib.rs".into()],
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: "Edit".into(),
        }),
    }
}

#[test]
fn pages_backwards_in_ascending_order_with_limit() {
    let contents = Contents {
        entries: (1..=6).map(|id| message(id, format!("m{id}"))).collect(),
        trimmed: Vec::new(),
    };
    let none = BTreeSet::new();
    let first = contents.page_before(EntryId(6), 2, &none);
    assert_eq!(
        first.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![EntryId(4), EntryId(5)]
    );
    assert!(first.has_more);
    assert!(!first.trimmed);

    let second = contents.page_before(EntryId(4), 2, &none);
    assert_eq!(
        second.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![EntryId(2), EntryId(3)]
    );
    assert!(second.has_more);
    assert!(!second.trimmed);

    let third = contents.page_before(EntryId(2), 2, &none);
    assert_eq!(
        third.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![EntryId(1)]
    );
    assert!(!third.has_more);
    assert!(!third.trimmed);
}

#[test]
fn zero_limit_uses_page_entry_cap_and_clamps_excessive_limit() {
    let contents = Contents {
        entries: (1..=250).map(|id| message(id, "x")).collect(),
        trimmed: Vec::new(),
    };
    let none = BTreeSet::new();
    let default_page = contents.page_before(EntryId(250), 0, &none);
    assert_eq!(default_page.entries.len(), MAX_HISTORY_PAGE_ENTRIES);
    assert!(default_page.has_more);

    let clamped = contents.page_before(EntryId(250), 9999, &none);
    assert_eq!(clamped.entries.len(), MAX_HISTORY_PAGE_ENTRIES);
    assert!(clamped.has_more);
}

#[test]
fn respects_text_and_media_budgets_while_always_making_progress() {
    let contents = Contents {
        entries: vec![
            diff_entry(1, 600 * 1024),
            diff_entry(2, 600 * 1024),
            diff_entry(3, 600 * 1024),
        ],
        trimmed: Vec::new(),
    };
    let none = BTreeSet::new();
    // Each diff is ~1.2 MiB, so only one fits inside the 1 MiB budget.
    let page = contents.page_before(EntryId(4), 10, &none);
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].id, EntryId(3));
    assert!(page.has_more);

    // Even a single entry larger than the page text budget is returned alone.
    let huge = Contents {
        entries: vec![diff_entry(1, MAX_HISTORY_PAGE_BYTES)],
        trimmed: Vec::new(),
    };
    let page = huge.page_before(EntryId(2), 10, &none);
    assert_eq!(page.entries.len(), 1);
    assert!(!page.has_more);

    // Media budget is enforced separately from text.
    let media = Contents {
        entries: vec![
            image_entry(1, 5 * 1024 * 1024),
            image_entry(2, 5 * 1024 * 1024),
        ],
        trimmed: Vec::new(),
    };
    let page = media.page_before(EntryId(3), 10, &none);
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].id, EntryId(2));
    assert!(page.has_more);
}

#[test]
fn skips_excluded_ids_and_reports_trimmed_once_exhausted() {
    let contents = Contents {
        entries: vec![
            message(1, "pinned first prompt"),
            message(50, "kept"),
            message(51, "already live"),
        ],
        trimmed: vec![Trimmed {
            from: EntryId(2),
            to: EntryId(49),
            prompts: Some(0),
        }],
    };
    let exclude = BTreeSet::from([EntryId(51)]);
    let page = contents.page_before(EntryId(52), 1, &exclude);
    assert_eq!(
        page.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![EntryId(50)]
    );
    assert!(page.has_more);
    assert!(!page.trimmed);

    let last = contents.page_before(EntryId(50), 10, &exclude);
    assert_eq!(
        last.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![EntryId(1)]
    );
    assert!(!last.has_more);
    assert!(last.trimmed);
}
